use super::{EndpointSpec, HostStream, PayloadKind, Permissions};
use crate::time::{Duration, Instant, SystemTime};
pub use EffectError as Error;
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
pub trait EffectBackend {
    fn wakeup(&self) -> &Wakeup;
    fn pending_io(&self) -> bool;
    fn post(
        &mut self,
        request: HostRequest,
        scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<RequestId>;
    fn host_endpoint(
        &self,
        _module: &str,
        _operation: &str,
        _kind: PayloadKind,
    ) -> Outcome<EndpointSpec> {
        Err(Error::Platform("host commands unavailable".into()))
    }
    fn host_stream(
        &self,
        _source: &str,
        _config: &[u8],
        _scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<HostStream> {
        Err(Error::Platform("host streams unavailable".into()))
    }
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

pub type RequestId = Box<dyn HostPoll>;
pub trait HostPoll {
    fn poll(&mut self) -> Option<Outcome<HostReply>>;
}

pub type StreamRx = Box<dyn EventStream>;
pub trait EventStream: std::any::Any {
    fn cancelled(&self) -> bool;
    fn deadline(&self, now: Instant) -> Option<Instant>;
    fn poll_next(&self, budget: &mut StreamBudget) -> Option<StreamEvent>;
}

pub trait Interrupt: Send + Sync {
    fn cancel(&self);
}

// Only invalidation hints cross this interface. Recheck the subscribed path.
pub type MonitorLease = Box<dyn Send>;
#[derive(Default)]
pub struct FileChange {
    pub paths: HashSet<PathBuf>,
    pub all: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Stamp {
    pub modified: SystemTime,
    pub size: u64,
    pub identity: Option<(u64, u64)>,
}

#[derive(Debug, PartialEq)]
pub enum SqlValue {
    Null,
    Integer(i64),
    Real(f64),
    Text(String),
    Blob(Vec<u8>),
}
pub const MAX_CLIPBOARD: usize = 1024 * 1024;
pub const MAX_HTTP_BODY: usize = glui_vm::JSON_BYTE_LIMIT;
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

pub type Outcome<T> = Result<T, EffectError>;

impl EffectError {
    pub fn detail_bytes(&self) -> usize {
        match self {
            Self::Network(s)
            | Self::Io(s)
            | Self::Clipboard(s)
            | Self::InvalidRequest(s)
            | Self::Database(s)
            | Self::Platform(s) => s.len(),
            _ => 0,
        }
    }
    pub(super) fn bounded(self) -> Self {
        if self.detail_bytes() > super::MAX_EVENT_DATA {
            Self::InvalidRequest("host error exceeds size limit".into())
        } else {
            self
        }
    }
}

#[derive(Debug)]
pub enum HostReply {
    Unit,
    Text(String),
    Bytes(Vec<u8>),
    Http(Response),
    Files(Vec<FileEntry>),
    Count(i64),
    Rows(Vec<Vec<SqlValue>>),
    Page(Page),
}

#[derive(Clone, PartialEq)]
pub struct Request {
    pub redirects: Redirects,
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub timeout: Duration,
}

#[derive(Debug)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

/// A statically registered, pure Rust operation. Parameter types are checked
/// where the ABI is decoded; only owned Send data reaches the CPU worker.
pub struct Module {
    reply_bytes: usize,
    pub invoke: Box<dyn FnOnce() -> Outcome<HostReply> + Send>,
}

impl Module {
    pub fn register<T: Send + 'static, R: 'static>(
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

pub enum HostRequest {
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
    HostBytes(String, String, Vec<u8>),
    Sidecar(SidecarRequest),
}

impl HostRequest {
    pub fn reply_budget(&self) -> usize {
        match self {
            Self::Read(..) => super::MAX_TEXT,
            Self::ReadClipboard => MAX_CLIPBOARD,
            Self::ListFiles(_) => 1024 * 1024,
            Self::Compute(module) => module.reply_bytes,
            Self::Sidecar(_) => glui_vm::JSON_BYTE_LIMIT,
            Self::Database(command) if !matches!(command.operation, Operation::Execute) => {
                MAX_RESULT_BYTES
            }
            Self::Platform(PlatformCommand::PickFile) => 4096,
            _ => 0,
        }
    }

    pub fn permission(&self) -> Option<&'static str> {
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
            Self::Host(..) | Self::HostBytes(..) => "host",
            Self::Sidecar(_) => "sidecar",
            Self::Compute(_) => return None,
        })
    }
}

/// Cooperative cancellation signal for a running host operation.
pub struct Cancellation {
    pub generation: u64,
    flag: AtomicBool,
    parent: Option<Arc<Self>>,
    streams: Mutex<Vec<std::sync::Weak<dyn Interrupt>>>,
}

impl Cancellation {
    pub fn new(parent: Option<&Arc<Self>>) -> Arc<Self> {
        Self::owned(parent, 0)
    }

    pub fn owned(parent: Option<&Arc<Self>>, generation: u64) -> Arc<Self> {
        Arc::new(Self {
            generation,
            flag: AtomicBool::new(false),
            parent: parent.cloned(),
            streams: Mutex::default(),
        })
    }

    pub fn register_stream(&self, mailbox: &Arc<dyn Interrupt>) {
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

    pub fn cancel(&self) {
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

pub fn cancelled(scope: Option<&Arc<Cancellation>>) -> bool {
    scope.is_some_and(|scope| scope.cancelled())
}

// Init can post work before the desktop event loop exists.
#[derive(Clone, Default)]
pub struct Wakeup(Arc<OnceLock<Box<dyn Fn() + Send + Sync>>>);

impl Wakeup {
    pub fn install(&self, wake: impl Fn() + Send + Sync + 'static) {
        self.0.get_or_init(|| Box::new(wake));
    }

    pub fn installed(&self) -> bool {
        self.0.get().is_some()
    }

    pub fn wake(&self) {
        if let Some(wake) = self.0.get() {
            wake();
        }
    }
}
pub const MAX_SQL: usize = 64 * 1024;
pub const MAX_VALUE: usize = 128 * 1024;
pub const MAX_PARAMS: usize = 128;
pub const MAX_RESULT_BYTES: usize = 2 * 1024 * 1024;
pub enum Operation {
    Execute,
    Query,
    Page { offset: i64, limit: i64 },
}

pub struct SqlCommand {
    pub name: String,
    pub sql: String,
    pub params: Vec<SqlValue>,
    pub operation: Operation,
}

#[derive(Debug)]
pub struct Page {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<SqlValue>>,
    pub has_more: bool,
}

pub enum PlatformCommand {
    Notify(String, String),
    PickFile,
    OpenLink(String),
}

pub struct SidecarRequest {
    pub helper: String,
    pub input: String,
    pub timeout: Duration,
}

impl SidecarRequest {
    pub fn new(helper: String, input: String, ms: i64) -> Outcome<Self> {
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
pub enum Transfer {
    Download(Request, String, bool),
    Upload(Request, String),
}

impl Transfer {
    pub fn authorize(permissions: Permissions) -> Outcome<()> {
        if permissions.allows("network") && permissions.allows("filesystem") {
            Ok(())
        } else {
            Err(Error::PermissionDenied)
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Redirects {
    Manual,
    Follow { remaining: u8, same_origin: bool },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resume {
    pub id: String,
    pub ms: i64,
}

impl Resume {
    pub fn normalized(&self) -> Self {
        Self {
            id: self.id.clone(),
            ms: self.ms.clamp(250, 60_000),
        }
    }

    pub fn delay(&self) -> Duration {
        Duration::from_millis(self.ms as u64)
    }
}

pub const DELIVERY_BYTES: usize = 64 * 1024;
#[derive(Debug)]
pub enum StreamEvent {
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
    pub fn bytes(&self) -> usize {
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
pub struct StreamBudget {
    pub delivered: bool,
    pub bytes: usize,
}
impl StreamBudget {
    /// Only an indivisible event can exceed a whole fresh turn.
    pub fn admit(&mut self, bytes: usize) -> bool {
        if self.delivered && self.bytes + bytes > DELIVERY_BYTES {
            return false;
        }
        self.delivered = true;
        self.bytes += bytes;
        true
    }
}
pub const TEMP_PREFIX: &str = ".glui-tmp-";
#[derive(Debug)]
pub struct FileEntry {
    pub name: String,
    pub is_directory: bool,
    pub size: u64,
}

pub fn component(name: &str) -> bool {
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

pub fn file_path(path: &str) -> bool {
    path.len() <= 4096 && path.split('/').all(component)
}

use std::io;
impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::NotFound => Self::NotFound,
            io::ErrorKind::AlreadyExists => Self::AlreadyExists,
            io::ErrorKind::InvalidInput
            | io::ErrorKind::NotADirectory
            | io::ErrorKind::IsADirectory => Self::InvalidPath,
            io::ErrorKind::PermissionDenied => Self::PermissionDenied,
            _ => Self::Io(error.to_string()),
        }
    }
}
