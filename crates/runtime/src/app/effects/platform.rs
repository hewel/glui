use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use super::backend::{Cancellation, Error, HostReply, Outcome, PlatformCommand};
use super::workers::Pending;

static DIALOGS: AtomicUsize = AtomicUsize::new(0);
static LAUNCHERS: AtomicUsize = AtomicUsize::new(0);

pub(super) fn start(
    command: PlatformCommand,
    parent: Option<&Arc<Cancellation>>,
    wakeup: super::backend::Wakeup,
) -> Outcome<Pending> {
    let slot = match command {
        PlatformCommand::PickFile => Slot::claim(&DIALOGS, 1)?,
        _ => Slot::claim(&LAUNCHERS, 4)?,
    };
    let cancellation = Cancellation::new(parent);
    let scope = cancellation.clone();
    let (tx, rx) = mpsc::channel();
    // Native modal dialogs are not guaranteed to expose an interruption API.
    // No VM state crosses this boundary; discarding the pending job abandons its
    // reply, and a process-wide slot prevents repeated reloads opening more dialogs.
    thread::Builder::new()
        .name("glui-platform".into())
        .spawn(move || {
            if !scope.cancelled() {
                let result = match command {
                    PlatformCommand::Notify(title, body) => notify(&title, &body),
                    PlatformCommand::PickFile => pick_file(),
                    PlatformCommand::OpenLink(url) => open_link(&url),
                };
                if !scope.cancelled() {
                    let _ = tx.send(result);
                    wakeup.wake();
                }
            }
            drop(slot);
        })?;
    Ok(Pending::interactive(rx, cancellation))
}

pub(super) fn valid_url_text(input: &str) -> bool {
    !input.is_empty()
        && input.len() <= 8192
        && !input
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
}

pub(super) fn http_url(input: &str) -> Outcome<url::Url> {
    let invalid =
        || Error::InvalidRequest("expected an absolute HTTP(S) URL without credentials".into());
    if !valid_url_text(input) {
        return Err(invalid());
    }
    let Some((scheme, rest)) = input.split_once("://") else {
        return Err(invalid());
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if !["http", "https"]
        .iter()
        .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
        || authority.is_empty()
        || authority.contains('@')
    {
        return Err(invalid());
    }
    let url = url::Url::parse(input).map_err(|_| invalid())?;
    if url.host().is_none() || !url.username().is_empty() || url.password().is_some() {
        return Err(invalid());
    }
    Ok(url)
}

fn open_link(input: &str) -> Outcome<HostReply> {
    let url = http_url(input)?;
    open::that(url.as_str())
        .map_err(|_| Error::Platform("the system could not open the link".into()))?;
    Ok(HostReply::Unit)
}

fn pick_file() -> Outcome<HostReply> {
    let path = rfd::FileDialog::new().pick_file().ok_or(Error::NotFound)?;
    let text = path
        .to_str()
        .filter(|name| name.len() <= 4096 && path.is_absolute())
        .ok_or(Error::InvalidPath)?;
    Ok(HostReply::Text(text.to_owned()))
}

fn notify(title: &str, body: &str) -> Outcome<HostReply> {
    if title.is_empty() || title.contains(['\0', '\n', '\r']) || body.contains('\0') {
        return Err(Error::InvalidRequest("invalid notification text".into()));
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    return Err(Error::Platform(
        "system notifications are unsupported on this target".into(),
    ));
    #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
    {
        // The freedesktop notification body allows markup. Treat it as text.
        #[cfg(target_os = "linux")]
        let body = body
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        notify_rust::Notification::new()
            .summary(title)
            .body(&body)
            .show()
            .map_err(|err| Error::Platform(format!("system notification failed: {err}")))?;
        Ok(HostReply::Unit)
    }
}

pub(super) struct Slot(&'static AtomicUsize);

impl Slot {
    pub(super) fn claim(counter: &'static AtomicUsize, limit: usize) -> Outcome<Self> {
        counter
            .try_update(Ordering::AcqRel, Ordering::Acquire, |used| {
                (used < limit).then_some(used + 1)
            })
            .map_err(|_| {
                Error::Platform("the system already has this kind of request in progress".into())
            })?;
        Ok(Self(counter))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}
