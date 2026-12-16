use super::Permissions;
use crate::time::{Duration, Instant, SystemTime};
pub(super) use EffectError as Error;
use glui_bytecode::abi::StreamFormat;
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
        mpsc::Receiver,
    },
};

/// Each accepted request returns its own nonblocking handle. Dropping it discards
/// delivery; the backend owns the lifetime of already accepted writes.
pub(in crate::app) trait EffectBackend {
    fn wakeup(&self) -> &Wakeup;
    fn pending_io(&self) -> bool;
    fn post(
        &mut self,
        request: HostRequest,
        scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<RequestId>;
    fn network_available(&self) -> bool;
    fn http(
        &self,
        request: Request,
        deadline: Instant,
        scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<RequestId>;
    fn receive(
        &self,
        request: Request,
        format: StreamFormat,
        resume: Option<Resume>,
        scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<StreamRx>;
    fn transfer(&self, transfer: Transfer, scope: Option<&Arc<Cancellation>>) -> Outcome<StreamRx>;
    fn monitor(&self, changes: Arc<Mutex<FileChange>>) -> Outcome<Receiver<Outcome<MonitorLease>>>;
    fn watch(&mut self, path: Arc<str>) -> Outcome<Receiver<Outcome<Option<Stamp>>>>;
}

pub(in crate::app) type RequestId = Box<dyn HostPoll>;
pub(in crate::app) trait HostPoll {
    fn poll(&mut self) -> Option<Outcome<HostReply>>;
}

pub(in crate::app) type StreamRx = Box<dyn EventStream>;
pub(in crate::app) trait EventStream {
    fn cancelled(&self) -> bool;
    fn deadline(&self, now: Instant) -> Option<Instant>;
    fn poll_next(&self, budget: &mut StreamBudget) -> Option<StreamEvent>;
    #[cfg(test)]
    fn on_block(&self, waiting: std::sync::mpsc::Sender<()>);
}

pub(super) trait Interrupt: Send + Sync {
    fn cancel(&self);
}

// Only invalidation hints cross this interface. Recheck the subscribed path.
pub(in crate::app) type MonitorLease = Box<dyn Send>;
#[derive(Default)]
pub(in crate::app) struct FileChange {
    pub(super) paths: HashSet<PathBuf>,
    pub(super) all: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::app) struct Stamp {
    pub(super) modified: SystemTime,
    pub(super) size: u64,
    pub(super) identity: Option<(u64, u64)>,
}

#[derive(Debug, PartialEq)]
pub(crate) enum SqlValue {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}
pub(super) const MAX_CLIPBOARD: usize = 1024 * 1024;
pub(super) const MAX_HTTP_BODY: usize = glui_vm::JSON_BYTE_LIMIT;
/// Recoverable operation failure, mapped one-to-one to `glui/effect.Error`.
/// Use `InvalidRequest` for bad input and `Platform` for host-specific failures.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum EffectError {
    NotFound,
    InvalidPath,
    PermissionDenied,
    Timeout,
    Network(String),
    Io(String),
    Clipboard(String),
    InvalidRequest(String),
    AlreadyExists,
    Database(String),
    Platform(String),
}

pub(in crate::app) type Outcome<T> = Result<T, EffectError>;

#[derive(Debug)]
pub(in crate::app) enum HostReply {
    Unit,
    Text(String),
    Http(Response),
    Files(Vec<FileEntry>),
    Count(i64),
    Rows(Vec<Vec<SqlValue>>),
    Page(Page),
}

#[derive(Clone, PartialEq)]
pub(in crate::app) struct Request {
    pub(super) redirects: Redirects,
    pub(super) method: String,
    pub(super) url: String,
    pub(super) headers: Vec<(String, String)>,
    pub(super) body: String,
    pub(super) timeout: Duration,
}

#[derive(Debug)]
pub(in crate::app) struct Response {
    pub(super) status: u16,
    pub(super) headers: Vec<(String, String)>,
    pub(super) body: String,
}

/// A statically registered, pure Rust operation. Parameter types are checked
/// where the ABI is decoded; only owned Send data reaches the CPU worker.
pub(in crate::app) struct Module {
    reply_bytes: usize,
    pub(super) invoke: Box<dyn FnOnce() -> Outcome<HostReply> + Send>,
}

impl Module {
    pub(super) fn register<T: Send + 'static, R: 'static>(
        arg: T,
        operation: fn(T) -> Outcome<R>,
        encode: fn(R) -> HostReply,
        reply_bytes: usize,
    ) -> Self {
        Self {
            reply_bytes,
            invoke: Box::new(move || operation(arg).map(encode)),
        }
    }
}

pub(in crate::app) enum HostRequest {
    Read(bool, String),
    Write(bool, String, String),
    Remove(bool, String),
    ReadClipboard,
    WriteClipboard(String),
    ListFiles(String),
    CreateFile(String, String),
    MakeDirectory(String),
    RemoveDirectory(String),
    Database(SqlCommand),
    Platform(PlatformCommand),
    Compute(Module),
    Host(String, String, String),
    Sidecar(SidecarRequest),
}

impl HostRequest {
    pub(super) fn reply_budget(&self) -> usize {
        match self {
            Self::Read(..) => super::MAX_TEXT,
            Self::ReadClipboard => MAX_CLIPBOARD,
            Self::ListFiles(_) => 1024 * 1024,
            Self::Compute(module) => module.reply_bytes,
            Self::Host(..) | Self::Sidecar(_) => glui_vm::JSON_BYTE_LIMIT,
            Self::Database(command) if !matches!(command.operation, Operation::Execute) => {
                MAX_RESULT_BYTES
            }
            Self::Platform(PlatformCommand::PickFile) => 4096,
            _ => 0,
        }
    }

    pub(super) fn permission(&self) -> Option<&'static str> {
        Some(match self {
            Self::Read(..)
            | Self::Write(..)
            | Self::Remove(..)
            | Self::ListFiles(_)
            | Self::CreateFile(..)
            | Self::MakeDirectory(_)
            | Self::RemoveDirectory(_) => "filesystem",
            Self::ReadClipboard | Self::WriteClipboard(_) => "clipboard",
            Self::Database(_) => "database",
            Self::Platform(PlatformCommand::Notify(..)) => "notifications",
            Self::Platform(PlatformCommand::PickFile) => "file_picker",
            Self::Platform(PlatformCommand::OpenLink(_)) => "open_links",
            Self::Host(..) => "host",
            Self::Sidecar(_) => "sidecar",
            Self::Compute(_) => return None,
        })
    }
}

/// Cooperative cancellation signal for a running host operation.
pub struct Cancellation {
    pub(super) generation: u64,
    flag: AtomicBool,
    parent: Option<Arc<Self>>,
    streams: Mutex<Vec<std::sync::Weak<dyn Interrupt>>>,
}

impl Cancellation {
    pub(super) fn new(parent: Option<&Arc<Self>>) -> Arc<Self> {
        Self::owned(parent, 0)
    }

    pub(super) fn owned(parent: Option<&Arc<Self>>, generation: u64) -> Arc<Self> {
        Arc::new(Self {
            generation,
            flag: AtomicBool::new(false),
            parent: parent.cloned(),
            streams: Mutex::default(),
        })
    }

    pub(super) fn register_stream(&self, mailbox: &Arc<dyn Interrupt>) {
        // Register on every ancestor: cancelling an outer scope must also
        // interrupt a producer asleep inside a nested named task.
        let mut scope = Some(self);
        while let Some(token) = scope {
            let mut streams = token.streams.lock().unwrap();
            if token.flag.load(Ordering::Acquire) {
                mailbox.cancel();
                return;
            }
            streams.retain(|entry| entry.strong_count() != 0);
            streams.push(Arc::downgrade(mailbox));
            scope = token.parent.as_deref();
        }
    }

    pub(super) fn cancel(&self) {
        self.flag.store(true, Ordering::Release);
        for mailbox in self
            .streams
            .lock()
            .unwrap()
            .drain(..)
            .filter_map(|m| m.upgrade())
        {
            mailbox.cancel();
        }
    }

    /// True after cancellation, replacement or teardown. Stop work promptly;
    /// the runtime discards the result but cannot undo committed side effects.
    pub fn cancelled(&self) -> bool {
        self.flag.load(Ordering::Acquire) || cancelled(self.parent.as_ref())
    }
}

pub(super) fn cancelled(scope: Option<&Arc<Cancellation>>) -> bool {
    scope.is_some_and(|scope| scope.cancelled())
}

// Init can post work before the desktop event loop exists.
#[derive(Clone, Default)]
pub(in crate::app) struct Wakeup(Arc<OnceLock<Box<dyn Fn() + Send + Sync>>>);

impl Wakeup {
    pub(super) fn install(&self, wake: impl Fn() + Send + Sync + 'static) {
        self.0.get_or_init(|| Box::new(wake));
    }

    pub(super) fn installed(&self) -> bool {
        self.0.get().is_some()
    }

    pub(super) fn wake(&self) {
        if let Some(wake) = self.0.get() {
            wake();
        }
    }
}
pub(super) const MAX_SQL: usize = 64 * 1024;
pub(super) const MAX_VALUE: usize = 128 * 1024;
pub(super) const MAX_PARAMS: usize = 128;
pub(super) const MAX_RESULT_BYTES: usize = 2 * 1024 * 1024;
pub(in crate::app) enum Operation {
    Execute,
    Query,
    Page { offset: i64, limit: i64 },
}

pub(in crate::app) struct SqlCommand {
    pub(super) name: String,
    pub(super) sql: String,
    pub(super) params: Vec<SqlValue>,
    pub(super) operation: Operation,
}

#[derive(Debug)]
pub(in crate::app) struct Page {
    pub(super) columns: Vec<String>,
    pub(super) rows: Vec<Vec<SqlValue>>,
    pub(super) has_more: bool,
}

pub(in crate::app) enum PlatformCommand {
    Notify(String, String),
    PickFile,
    OpenLink(String),
}

pub(in crate::app) struct SidecarRequest {
    pub(super) helper: String,
    pub(super) input: String,
    pub(super) timeout: Duration,
}

impl SidecarRequest {
    pub(super) fn new(helper: String, input: String, ms: i64) -> Outcome<Self> {
        if !(1..=64).contains(&helper.len())
            || !helper
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(Error::InvalidRequest("invalid sidecar key".into()));
        }
        if !(1..=120_000).contains(&ms) {
            return Err(Error::InvalidRequest(
                "sidecar timeout must be 1–120000 ms".into(),
            ));
        }
        Ok(Self {
            helper,
            input,
            timeout: Duration::from_millis(ms as u64),
        })
    }
}
pub(in crate::app) enum Transfer {
    Download(Request, String, bool),
    Upload(Request, String),
}

impl Transfer {
    pub(super) fn authorize(permissions: Permissions) -> Outcome<()> {
        if permissions.allows("network") && permissions.allows("filesystem") {
            Ok(())
        } else {
            Err(Error::PermissionDenied)
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
pub(in crate::app) enum Redirects {
    Manual,
    Follow { remaining: u8, same_origin: bool },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::app) struct Resume {
    pub(super) id: String,
    pub(super) ms: i64,
}

impl Resume {
    pub(super) fn normalized(&self) -> Self {
        Self {
            id: self.id.clone(),
            ms: self.ms.clamp(250, 60_000),
        }
    }

    pub(super) fn delay(&self) -> Duration {
        Duration::from_millis(self.ms as u64)
    }
}

pub(super) const DELIVERY_BYTES: usize = 64 * 1024;
#[derive(Debug)]
pub(in crate::app) enum StreamEvent {
    Connected(u16, Vec<(String, String)>),
    Reconnect(Resume, Error),
    Text(String),
    Event {
        id: String,
        event: String,
        data: String,
    },
    Transferred(u16, Vec<(String, String)>, u64),
    Progress {
        transferred: u64,
        total: Option<u64>,
    },
    Terminal(Outcome<()>),
}

impl StreamEvent {
    pub(super) fn bytes(&self) -> usize {
        match self {
            Self::Connected(_, headers) | Self::Transferred(_, headers, _) => {
                headers.iter().map(|(k, v)| k.len() + v.len()).sum()
            }
            Self::Reconnect(resume, _) => resume.id.len(),
            Self::Text(text) => text.len(),
            Self::Event { id, event, data } => id.len() + event.len() + data.len(),
            Self::Progress { .. } | Self::Terminal(_) => 0,
        }
    }
}

#[derive(Default)]
pub(in crate::app) struct StreamBudget {
    pub(super) delivered: bool,
    pub(super) bytes: usize,
}
pub(super) const TEMP_PREFIX: &str = ".glui-tmp-";
#[derive(Debug)]
pub(in crate::app) struct FileEntry {
    pub(super) name: String,
    pub(super) is_directory: bool,
    pub(super) size: u64,
}

pub(super) fn component(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 255
        || name.ends_with(['.', ' '])
        || name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
        || name.chars().any(char::is_control)
        || name
            .get(..TEMP_PREFIX.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(TEMP_PREFIX))
    {
        return false;
    }
    // Reject Windows device names on all platforms; files must remain portable.
    let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
    !["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
        && !stem.get(..3).is_some_and(|prefix| {
            (prefix.eq_ignore_ascii_case("COM") || prefix.eq_ignore_ascii_case("LPT"))
                && matches!(
                    &stem[3..],
                    "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
        })
}

pub(super) fn file_path(path: &str) -> bool {
    path.len() <= 4096 && path.split('/').all(component)
}
