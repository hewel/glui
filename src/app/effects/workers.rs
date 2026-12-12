use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::storage::{Stamp, Storage};

#[derive(Debug)]
pub(super) enum Error {
    NotFound,
    InvalidPath,
    PermissionDenied,
    Timeout,
    Network(String),
    Io(String),
    Clipboard(String),
    InvalidRequest(String),
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        #[cfg(unix)]
        if error.raw_os_error() == Some(libc::ELOOP) {
            return Self::InvalidPath;
        }
        match error.kind() {
            io::ErrorKind::NotFound => Self::NotFound,
            io::ErrorKind::InvalidInput
            | io::ErrorKind::NotADirectory
            | io::ErrorKind::IsADirectory => Self::InvalidPath,
            io::ErrorKind::PermissionDenied => Self::PermissionDenied,
            _ => Self::Io(error.to_string()),
        }
    }
}

pub(super) type Outcome<T> = Result<T, Error>;

#[derive(Debug)]
pub(super) enum Reply {
    Unit,
    Text(String),
    Http(Response),
}

pub(super) struct Request {
    pub(super) method: String,
    pub(super) url: String,
    pub(super) headers: Vec<(String, String)>,
    pub(super) body: String,
    pub(super) timeout: Duration,
}

#[derive(Debug)]
pub(super) struct Response {
    pub(super) status: u16,
    pub(super) headers: Vec<(String, String)>,
    pub(super) body: String,
}

pub(super) enum Task {
    Read(bool, String),
    Write(bool, String, String),
    Remove(bool, String),
    ReadClipboard,
    WriteClipboard(String),
}

pub(super) struct Cancellation {
    flag: AtomicBool,
    parent: Option<Arc<Self>>,
}

impl Cancellation {
    pub(super) fn new(parent: Option<&Arc<Self>>) -> Arc<Self> {
        Arc::new(Self {
            flag: AtomicBool::new(false),
            parent: parent.cloned(),
        })
    }

    pub(super) fn cancel(&self) {
        self.flag.store(true, Ordering::Relaxed);
    }

    pub(super) fn cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed) || cancelled(self.parent.as_ref())
    }
}

pub(super) fn cancelled(scope: Option<&Arc<Cancellation>>) -> bool {
    scope.is_some_and(|scope| scope.cancelled())
}

type Action<State> = Box<dyn FnOnce(&mut State) + Send>;

struct Lane<State> {
    worker: Option<(Sender<Action<State>>, JoinHandle<()>)>,
}

impl<State: 'static> Lane<State> {
    fn post<T: Send + 'static>(
        &mut self,
        name: &str,
        initial: impl FnOnce() -> State + Send + 'static,
        action: impl FnOnce(&mut State) -> Option<Outcome<T>> + Send + 'static,
    ) -> Outcome<Receiver<Outcome<T>>> {
        if self.worker.is_none() {
            let (tx, rx) = mpsc::channel::<Action<State>>();
            let worker = thread::Builder::new().name(name.into()).spawn(move || {
                let mut state = initial();
                for action in rx {
                    action(&mut state);
                }
            })?;
            self.worker = Some((tx, worker));
        }
        let (replies, rx) = mpsc::channel();
        let (tx, _) = self.worker.as_ref().expect("worker started");
        tx.send(Box::new(move |state| {
            if let Some(result) = action(state) {
                let _ = replies.send(result);
            }
        }))
        .map_err(|_| disconnected())?;
        Ok(rx)
    }
}

impl<State> Drop for Lane<State> {
    fn drop(&mut self) {
        // Close the lane, then drain work already accepted. In particular, a
        // replacement runtime must not start writing before this one finishes.
        if let Some((tx, worker)) = self.worker.take() {
            drop(tx);
            let _ = worker.join();
        }
    }
}

pub(super) struct Pending {
    pub(super) rx: Receiver<Outcome<Reply>>,
    _disk: Option<Arc<()>>,
}

pub(super) struct Workers {
    pub(super) storage: Arc<Storage>,
    disk: Lane<Arc<Storage>>,
    clipboard: Lane<Option<arboard::Clipboard>>,
    disk_pending: Arc<()>,
    network: Arc<()>,
}

impl Workers {
    pub(super) fn new(storage: Storage) -> Self {
        Self {
            storage: Arc::new(storage),
            disk: Lane { worker: None },
            clipboard: Lane { worker: None },
            disk_pending: Arc::new(()),
            network: Arc::new(()),
        }
    }

    pub(super) fn post(
        &mut self,
        task: Task,
        scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<Pending> {
        let scope = scope.cloned();
        let disk = match task {
            Task::ReadClipboard | Task::WriteClipboard(_) => {
                let rx = self.clipboard.post(
                    "gleam-ui-clipboard",
                    || None,
                    move |clipboard| {
                        (!cancelled(scope.as_ref())).then(|| access_clipboard(clipboard, task))
                    },
                )?;
                return Ok(Pending { rx, _disk: None });
            }
            task => task,
        };
        let storage = self.storage.clone();
        let ticket = self.disk_pending.clone();
        let rx = self.disk.post(
            "gleam-ui-storage",
            || storage,
            move |storage| {
                let result = (!cancelled(scope.as_ref())).then(|| {
                    storage.claim()?;
                    match disk {
                        Task::Read(local, path) => storage.read(local, &path).map(Reply::Text),
                        Task::Write(local, path, text) => {
                            storage.write(local, &path, &text).map(|()| Reply::Unit)
                        }
                        Task::Remove(local, path) => {
                            storage.remove(local, &path).map(|()| Reply::Unit)
                        }
                        _ => unreachable!("clipboard operations use their own lane"),
                    }
                });
                drop(ticket);
                result
            },
        )?;
        // Count both accepted disk work and its undelivered update. Reload can
        // then neither overtake the write nor discard a completed read callback.
        Ok(Pending {
            rx,
            _disk: Some(self.disk_pending.clone()),
        })
    }

    pub(super) fn pending_io(&self) -> bool {
        Arc::strong_count(&self.disk_pending) > 1
    }

    pub(super) fn watch(&mut self, path: Arc<str>) -> Outcome<Receiver<Outcome<Option<Stamp>>>> {
        let storage = self.storage.clone();
        self.disk.post(
            "gleam-ui-storage",
            || storage,
            move |storage| Some(storage.stamp(&path)),
        )
    }

    pub(super) fn network_available(&self) -> bool {
        Arc::strong_count(&self.network) <= 4
    }

    pub(super) fn http(&self, request: Request, deadline: Instant) -> Outcome<Http> {
        let request = http_request(request)?;
        let timeout = deadline.saturating_duration_since(Instant::now());
        if timeout.is_zero() {
            return Err(Error::Timeout);
        }
        let mut config = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .allow_non_standard_methods(true)
            .timeout_global(Some(timeout));
        // Local services must stay local even when the environment uses a proxy.
        if request.uri().host().is_some_and(|host| {
            host.eq_ignore_ascii_case("localhost")
                || host
                    .trim_matches(['[', ']'])
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
        }) {
            config = config.proxy(None);
        }
        let agent = ureq::Agent::new_with_config(config.build());
        let worker_agent = agent.clone();
        let slot = self.network.clone();
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("gleam-ui-http".into())
            .spawn(move || {
                let result = http(&worker_agent, request).map(Reply::Http);
                drop(slot);
                let _ = tx.send(result);
            })?;
        Ok(Http {
            agent: Some(agent),
            rx,
        })
    }
}

fn access_clipboard(clipboard: &mut Option<arboard::Clipboard>, task: Task) -> Outcome<Reply> {
    let error = |error: arboard::Error| Error::Clipboard(error.to_string());
    if clipboard.is_none() {
        *clipboard = Some(arboard::Clipboard::new().map_err(error)?);
    }
    let clipboard = clipboard.as_mut().expect("clipboard initialized");
    match task {
        Task::ReadClipboard => clipboard.get_text().map(Reply::Text),
        Task::WriteClipboard(text) => clipboard.set_text(text).map(|()| Reply::Unit),
        _ => unreachable!("only clipboard operations reach this lane"),
    }
    .map_err(error)
}

pub(super) fn disconnected() -> Error {
    Error::Io("the effect worker stopped before returning a result".into())
}

pub(super) struct Http {
    agent: Option<ureq::Agent>,
    pub(super) rx: Receiver<Outcome<Reply>>,
}

impl Drop for Http {
    fn drop(&mut self) {
        if let Some(agent) = self.agent.take() {
            agent.shutdown();
        }
    }
}

fn http_request(request: Request) -> Outcome<ureq::http::Request<String>> {
    let invalid = |error: ureq::http::Error| Error::InvalidRequest(error.to_string());
    let mut builder = ureq::http::Request::builder()
        .method(request.method.as_str())
        .uri(request.url);
    for (name, value) in request.headers {
        builder = builder.header(name, value);
    }
    let request = builder.body(request.body).map_err(invalid)?;
    if !matches!(request.uri().scheme_str(), Some("http" | "https"))
        || request.uri().host().is_none()
    {
        return Err(Error::InvalidRequest(
            "expected an absolute HTTP or HTTPS URL".into(),
        ));
    }
    Ok(request)
}

fn http(agent: &ureq::Agent, request: ureq::http::Request<String>) -> Outcome<Response> {
    let network_error = |error: ureq::Error| match &error {
        ureq::Error::Timeout(_) => Error::Timeout,
        ureq::Error::Io(io) if io.kind() == io::ErrorKind::TimedOut => Error::Timeout,
        _ => Error::Network(error.to_string()),
    };
    let mut response = if request.body().is_empty() {
        agent.run(request.map(|_| ()))
    } else {
        agent.run(request)
    }
    .map_err(network_error)?;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_owned(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect();
    let body = response
        .body_mut()
        .with_config()
        .limit(10 * 1024 * 1024)
        .read_to_string()
        .map_err(network_error)?;
    Ok(Response {
        status,
        headers,
        body,
    })
}
