use crate::time::{Duration, Instant};
use std::io::{self, Read};
use std::sync::{Arc, Mutex};

use ureq::http::{Method, header};
use url::Url;

use super::platform;
use super::workers::{
    Cancellation, Error, MAX_HTTP_BODY, Outcome, Request, Response, disconnected,
};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Redirects {
    Manual,
    Follow { remaining: u8, same_origin: bool },
}

#[derive(Clone, Default)]
pub(super) struct Pool(Arc<Mutex<Vec<ureq::Agent>>>);

// Shutdown interrupts every clone. Only a completed, consumed response may
// return its agent to the pool; dropping an active job interrupts its I/O.
pub(super) struct Lease {
    agent: Option<ureq::Agent>,
    pool: Pool,
}

impl Pool {
    pub(super) fn lease(&self) -> Outcome<Lease> {
        let idle = self.0.lock().map_err(|_| disconnected())?.pop();
        let agent = idle.unwrap_or_else(|| {
            ureq::Agent::config_builder()
                .http_status_as_error(false)
                .allow_non_standard_methods(true)
                .max_redirects(0)
                .max_redirects_will_error(false)
                .max_response_header_size(super::MAX_EVENT_DATA)
                .build()
                .into()
        });
        Ok(Lease {
            agent: Some(agent),
            pool: self.clone(),
        })
    }
}

impl Lease {
    pub(super) fn agent(&self) -> &ureq::Agent {
        self.agent.as_ref().expect("active HTTP lease")
    }

    pub(super) fn recycle(&mut self, capacity: usize) {
        if let Ok(mut idle) = self.pool.0.lock()
            && idle.len() < capacity
            && let Some(agent) = self.agent.take()
        {
            idle.push(agent);
        }
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(agent) = self.agent.take() {
            agent.shutdown();
        }
    }
}

fn remaining(deadline: Instant, scope: Option<&Cancellation>) -> Outcome<Duration> {
    if scope.is_some_and(Cancellation::cancelled) {
        return Err(Error::Network("HTTP request cancelled".into()));
    }
    deadline
        .checked_duration_since(Instant::now())
        .filter(|time| !time.is_zero())
        .ok_or(Error::Timeout)
}

pub(super) fn network_error(error: ureq::Error) -> Error {
    match error {
        ureq::Error::Timeout(_) => Error::Timeout,
        ureq::Error::Io(io) if io.kind() == io::ErrorKind::TimedOut => Error::Timeout,
        _ => Error::Network("HTTP transport or response decoding failed".into()),
    }
}

pub(super) fn redirect_url(current: &Url, location: &str, same_origin: bool) -> Outcome<Url> {
    let invalid = || Error::Network("invalid HTTP redirect URL".into());
    // URL joining repairs malformed authorities and backslashes. Apply the
    // same input restrictions as an initial request before normalization.
    if !platform::valid_url_text(location) {
        return Err(invalid());
    }
    let target = if location.starts_with("//") {
        platform::http_url(&format!("{}:{location}", current.scheme())).map_err(|_| invalid())?
    } else if location
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .contains(':')
    {
        platform::http_url(location).map_err(|_| invalid())?
    } else {
        current.join(location).map_err(|_| invalid())?
    };
    if target.as_str().len() > 8192 {
        return Err(invalid());
    }
    if current.scheme() == "https" && target.scheme() == "http" {
        return Err(Error::Network("HTTPS redirect downgrade refused".into()));
    }
    if same_origin && !same_http_origin(current, &target) {
        return Err(Error::Network("cross-origin redirect refused".into()));
    }
    Ok(target)
}

fn same_http_origin(a: &Url, b: &Url) -> bool {
    // Url canonicalizes HTTP host case and default ports during parsing.
    a.scheme() == b.scheme() && a.host() == b.host() && a.port() == b.port()
}

type ResponseBody = ureq::http::Response<ureq::Body>;

pub(super) enum Timeout {
    Total(Instant),
    Stream(Duration),
}

pub(super) fn send_request(
    agent: &ureq::Agent,
    request: Request,
    timeout: Timeout,
    scope: Option<&Cancellation>,
) -> Outcome<(ResponseBody, Url, Instant)> {
    send(agent, request, timeout, scope, None)
}

pub(super) fn send_upload(
    agent: &ureq::Agent,
    request: Request,
    token: &Cancellation,
    reader: &mut dyn Read,
    length: u64,
) -> Outcome<ResponseBody> {
    if request.redirects != Redirects::Manual {
        return Err(Error::InvalidRequest(
            "uploads require Manual redirects".into(),
        ));
    }
    let timeout = Timeout::Total(Instant::now() + request.timeout);
    send(agent, request, timeout, Some(token), Some((reader, length)))
        .map(|(response, _, _)| response)
}

fn send(
    agent: &ureq::Agent,
    request: Request,
    timeout: Timeout,
    scope: Option<&Cancellation>,
    mut upload: Option<(&mut dyn Read, u64)>,
) -> Outcome<(ResponseBody, Url, Instant)> {
    let deadline = match timeout {
        Timeout::Total(until) => until,
        Timeout::Stream(_) => Instant::now() + request.timeout,
    };
    remaining(deadline, scope)?;
    let mut url = platform::http_url(&request.url)?;
    let mut redirects = request.redirects;
    let mut builder = ureq::http::Request::builder().method(request.method.as_str());
    for (name, value) in request.headers {
        if upload.is_some()
            && (name.eq_ignore_ascii_case("content-length")
                || name.eq_ignore_ascii_case("transfer-encoding"))
        {
            continue;
        }
        builder = builder.header(name, value);
    }
    if let Some((_, length)) = &upload {
        builder = builder.header(header::CONTENT_LENGTH, *length);
    }
    let invalid = || Error::InvalidRequest("invalid HTTP method, URL, or header".into());
    let mut template = builder.body(request.body.as_str()).map_err(|_| invalid())?;
    loop {
        url.set_fragment(None);
        *template.uri_mut() = url.as_str().parse().map_err(|_| invalid())?;
        let mut config = agent.configure_request(template.clone());
        // Re-evaluate proxy bypass on each hop, not just the initial origin.
        let local = match url.host() {
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            Some(url::Host::Domain("localhost")) => true,
            _ => false,
        };
        if local {
            config = config.proxy(None);
        }
        let left = Some(remaining(deadline, scope)?);
        let hop = match timeout {
            Timeout::Total(_) => config.timeout_global(left),
            // A global or receive-body timeout would kill healthy long-lived streams.
            Timeout::Stream(idle) => config
                .timeout_resolve(left)
                .timeout_connect(left)
                .timeout_send_request(left)
                .timeout_send_body(left)
                .timeout_recv_response(left)
                .timeout_per_read(Some(idle)),
        }
        .build();
        let response = if let Some((reader, _)) = upload.take() {
            agent.run(hop.map(|_| ureq::SendBody::from_reader(reader)))
        } else if hop.body().is_empty() {
            agent.run(hop.map(|_| ()))
        } else {
            agent.run(hop)
        }
        .map_err(network_error)?;
        remaining(deadline, scope)?;
        let status = response.status().as_u16();
        let (
            Redirects::Follow {
                remaining: hops,
                same_origin,
            },
            301 | 302 | 303 | 307 | 308,
            Some(location),
        ) = (
            &mut redirects,
            status,
            response.headers().get(header::LOCATION),
        )
        else {
            return Ok((response, url, deadline));
        };
        if *hops == 0 {
            return Err(Error::Network("too many redirects".into()));
        }
        *hops -= 1;
        let location = location
            .to_str()
            .map_err(|_| Error::Network("invalid Location header".into()))?;
        let target = redirect_url(&url, location, *same_origin)?;
        if !same_http_origin(&url, &target) {
            for name in [
                "authorization",
                "proxy-authorization",
                "cookie",
                "x-api-key",
                "host",
            ] {
                template.headers_mut().remove(name);
            }
        }
        if status == 303 || (matches!(status, 301 | 302) && template.method() == Method::POST) {
            *template.method_mut() = Method::GET;
            *template.body_mut() = "";
            for name in [
                header::CONTENT_TYPE,
                header::CONTENT_LENGTH,
                header::TRANSFER_ENCODING,
            ] {
                template.headers_mut().remove(name);
            }
        }
        url = target;
    }
}

pub(super) fn headers(headers: &ureq::http::HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_owned(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect()
}

pub(super) fn read_text(
    response: ResponseBody,
    deadline: Instant,
    scope: Option<&Cancellation>,
) -> Outcome<Response> {
    let (parts, body) = response.into_parts();
    let headers = headers(&parts.headers);
    // Preserve ureq's existing lossy decoding for text/* responses.
    let reader = if body
        .mime_type()
        .is_some_and(|mime| mime.starts_with("text/"))
    {
        body.into_with_config().lossy_utf8(true).reader()
    } else {
        body.into_reader()
    };
    let body = read_body(reader, deadline, scope)?;
    Ok(Response {
        status: parts.status.as_u16(),
        headers,
        body,
    })
}

pub(super) fn read_body(
    mut reader: impl Read,
    deadline: Instant,
    scope: Option<&Cancellation>,
) -> Outcome<String> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 16 * 1024];
    loop {
        remaining(deadline, scope)?;
        let limit = chunk.len().min(MAX_HTTP_BODY - bytes.len() + 1);
        let count = reader
            .read(&mut chunk[..limit])
            .map_err(|e| network_error(e.into()))?;
        remaining(deadline, scope)?;
        if count == 0 {
            return String::from_utf8(bytes)
                .map_err(|_| Error::Network("invalid UTF-8 response".into()));
        }
        if bytes.len() + count > MAX_HTTP_BODY {
            return Err(Error::Network("HTTP response exceeds 10 MiB".into()));
        }
        bytes.extend_from_slice(&chunk[..count]);
    }
}
