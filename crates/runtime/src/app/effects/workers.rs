use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rusqlite::types::Value as SqlValue;

use super::storage::{FileEntry, Stamp, Storage};
use super::{database, platform, stream};

pub(super) const MAX_CLIPBOARD: usize = 1024 * 1024;
pub(super) const MAX_HTTP_BODY: usize = glui_vm::JSON_BYTE_LIMIT;
const QUEUE_SIZE: usize = 32;
const HTTP_CONCURRENCY: usize = 4;
static HTTP_ACTIVE: AtomicUsize = AtomicUsize::new(0);

#[cfg(test)]
pub(super) static HTTP_TEST: Mutex<()> = Mutex::new(());

#[test]
fn long_connections_leave_all_short_request_slots_available() {
    let _guard = HTTP_TEST.lock().unwrap();
    let mut streams: Vec<_> = (0..8).map(|_| stream::claim_slot().unwrap()).collect();
    assert!(stream::claim_slot().is_err());
    let _short: Vec<_> = (0..4)
        .map(|_| platform::Slot::claim(&HTTP_ACTIVE, HTTP_CONCURRENCY).unwrap())
        .collect();
    streams.pop();
    assert!(stream::claim_slot().is_ok());
}

/// Recoverable operation failure, mapped one-to-one to `glui/effect.Error`.
/// Use `InvalidRequest` for bad input and `Platform` for host-specific failures.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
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

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        #[cfg(unix)]
        if error.raw_os_error() == Some(libc::ELOOP) {
            return Self::InvalidPath;
        }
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

pub(super) type Outcome<T> = Result<T, Error>;

#[derive(Debug)]
pub(super) enum Reply {
    Unit,
    Text(String),
    Http(Response),
    Files(Vec<FileEntry>),
    Count(i64),
    Rows(Vec<Vec<SqlValue>>),
    Page(database::Page),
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

/// A statically registered, pure Rust operation. Parameter types are checked
/// where the ABI is decoded; only owned Send data reaches the CPU worker.
pub(super) struct Module {
    reply_bytes: usize,
    invoke: Box<dyn FnOnce() -> Outcome<Reply> + Send>,
}

impl Module {
    pub(super) fn register<T: Send + 'static, R: 'static>(
        arg: T,
        operation: fn(T) -> Outcome<R>,
        encode: fn(R) -> Reply,
        reply_bytes: usize,
    ) -> Self {
        Self {
            reply_bytes,
            invoke: Box::new(move || operation(arg).map(encode)),
        }
    }
}

pub(super) enum Task {
    Read(bool, String),
    Write(bool, String, String),
    Remove(bool, String),
    ReadClipboard,
    WriteClipboard(String),
    ListFiles(String),
    CreateFile(String, String),
    MakeDirectory(String),
    RemoveDirectory(String),
    Database(database::Command),
    Platform(platform::Command),
    Compute(Module),
    Host(String, String, String),
    Sidecar(super::sidecar::Request),
}

impl Task {
    pub(super) fn reply_budget(&self) -> usize {
        match self {
            Self::Read(..) => super::MAX_TEXT,
            Self::ReadClipboard => MAX_CLIPBOARD,
            Self::ListFiles(_) => 1024 * 1024,
            Self::Compute(module) => module.reply_bytes,
            Self::Host(..) | Self::Sidecar(_) => glui_vm::JSON_BYTE_LIMIT,
            Self::Database(command)
                if !matches!(command.operation, database::Operation::Execute) =>
            {
                database::MAX_RESULT_BYTES
            }
            Self::Platform(platform::Command::PickFile) => 4096,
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
            Self::Platform(platform::Command::Notify(..)) => "notifications",
            Self::Platform(platform::Command::PickFile) => "file_picker",
            Self::Platform(platform::Command::OpenLink(_)) => "open_links",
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
    streams: Mutex<Vec<std::sync::Weak<stream::Mailbox>>>,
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

    pub(super) fn register_stream(&self, mailbox: &Arc<stream::Mailbox>) {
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
pub(super) struct Wakeup(Arc<OnceLock<Box<dyn Fn() + Send + Sync>>>);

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

type Action<State> = Box<dyn FnOnce(&mut State) + Send>;

struct Lane<State> {
    worker: Option<(SyncSender<Action<State>>, JoinHandle<()>)>,
}

impl<State: 'static> Lane<State> {
    fn post<T: Send + 'static>(
        &mut self,
        name: &str,
        wakeup: Wakeup,
        initial: impl FnOnce() -> State + Send + 'static,
        action: impl FnOnce(&mut State) -> Option<Outcome<T>> + Send + 'static,
    ) -> Outcome<Receiver<Outcome<T>>> {
        if self.worker.is_none() {
            let (tx, rx) = mpsc::sync_channel::<Action<State>>(QUEUE_SIZE);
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
        tx.try_send(Box::new(move |state| {
            if let Some(result) = action(state) {
                let _ = replies.send(result);
                wakeup.wake();
            }
        }))
        .map_err(|err| match err {
            TrySendError::Full(_) => Error::Io("the effect queue is full".into()),
            TrySendError::Disconnected(_) => disconnected(),
        })?;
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
    cancellation: Option<Arc<Cancellation>>,
}

impl Pending {
    pub(super) fn interactive(
        rx: Receiver<Outcome<Reply>>,
        cancellation: Arc<Cancellation>,
    ) -> Self {
        Self {
            rx,
            _disk: None,
            cancellation: Some(cancellation),
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(scope) = &self.cancellation {
            scope.cancel();
        }
    }
}

// A clipboard backend owns the platform selection, not just a VM handle. Keep
// it alive across windows/reloads. These bounded lanes can't stall VM replacement.
static CLIPBOARD: Mutex<Lane<Option<arboard::Clipboard>>> = Mutex::new(Lane { worker: None });
static CPU: Mutex<Lane<()>> = Mutex::new(Lane { worker: None });

struct Disk {
    storage: Arc<Storage>,
    database: database::Cache,
}

impl Disk {
    fn new(storage: Arc<Storage>) -> Self {
        Self {
            storage,
            database: None,
        }
    }
}

pub(super) struct Workers {
    pub(super) hosts: crate::HostRegistry,
    sidecars: Arc<Mutex<Lane<()>>>,
    pub(super) wakeup: Wakeup,
    pub(super) streams: Arc<stream::Backlog>,
    idle_http: Arc<Mutex<Vec<(bool, ureq::Agent)>>>,
    pub(super) storage: Arc<Storage>,
    disk: Arc<Mutex<Lane<Disk>>>,
    disk_pending: Arc<()>,
}

impl Workers {
    pub(super) fn new(storage: Storage) -> Self {
        Self {
            hosts: Default::default(),
            sidecars: Arc::new(Mutex::new(Lane { worker: None })),
            wakeup: Wakeup::default(),
            streams: Arc::default(),
            idle_http: Default::default(),
            storage: Arc::new(storage),
            disk: Arc::new(Mutex::new(Lane { worker: None })),
            disk_pending: Arc::new(()),
        }
    }

    // Secondary windows and replacements post to the same FIFO so a new VM
    // cannot overtake work submitted by the old one. Reply counts remain local.
    pub(super) fn fork(&self) -> Self {
        Self {
            hosts: self.hosts.clone(),
            sidecars: self.sidecars.clone(),
            wakeup: self.wakeup.clone(),
            streams: self.streams.clone(),
            idle_http: self.idle_http.clone(),
            storage: self.storage.clone(),
            disk: self.disk.clone(),
            disk_pending: Arc::new(()),
        }
    }

    pub(super) fn post(
        &mut self,
        task: Task,
        scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<Pending> {
        let disk = match task {
            Task::ReadClipboard | Task::WriteClipboard(_) => {
                let cancellation = Cancellation::new(scope);
                let scope = cancellation.clone();
                let rx = CLIPBOARD.lock().map_err(|_| disconnected())?.post(
                    "glui-clipboard",
                    self.wakeup.clone(),
                    || None,
                    move |clipboard| {
                        (!scope.cancelled()).then(|| access_clipboard(clipboard, task))
                    },
                )?;
                return Ok(Pending::interactive(rx, cancellation));
            }
            Task::Sidecar(request) => {
                let cancellation = Cancellation::new(scope);
                let scope = cancellation.clone();
                let rx = self.sidecars.lock().map_err(|_| disconnected())?.post(
                    "glui-sidecar",
                    self.wakeup.clone(),
                    || (),
                    move |_| (!scope.cancelled()).then(|| request.run(&scope).map(Reply::Text)),
                )?;
                return Ok(Pending::interactive(rx, cancellation));
            }
            Task::Host(module, operation, payload) => {
                let handler = self.hosts.lookup(&module, &operation)?;
                let cancellation = Cancellation::new(scope);
                let scope = cancellation.clone();
                let rx = CPU.lock().map_err(|_| disconnected())?.post(
                    "glui-cpu",
                    self.wakeup.clone(),
                    || (),
                    move |_| {
                        (!scope.cancelled()).then(|| super::host::invoke(handler, &payload, &scope))
                    },
                )?;
                return Ok(Pending::interactive(rx, cancellation));
            }
            Task::Compute(module) => {
                let cancellation = Cancellation::new(scope);
                let scope = cancellation.clone();
                let rx = CPU.lock().map_err(|_| disconnected())?.post(
                    "glui-cpu",
                    self.wakeup.clone(),
                    || (),
                    move |_| (!scope.cancelled()).then(|| (module.invoke)()),
                )?;
                return Ok(Pending::interactive(rx, cancellation));
            }
            Task::Platform(command) => return platform::start(command, scope, self.wakeup.clone()),
            task => task,
        };
        let scope = scope.cloned();
        let storage = self.storage.clone();
        let ticket = self.disk_pending.clone();
        let rx = self.disk.lock().map_err(|_| disconnected())?.post(
            "glui-storage",
            self.wakeup.clone(),
            || Disk::new(storage),
            move |Disk { storage, database }| {
                let result = (!cancelled(scope.as_ref())).then(|| {
                    let _lease = storage.claim()?;
                    if cancelled(scope.as_ref()) {
                        return Err(Error::Timeout);
                    }
                    match disk {
                        Task::Read(local, path) => storage.read(local, &path).map(Reply::Text),
                        Task::Write(local, path, text) => {
                            storage.write(local, &path, &text).map(|()| Reply::Unit)
                        }
                        Task::Remove(local, path) => {
                            storage.remove(local, &path).map(|()| Reply::Unit)
                        }
                        Task::ListFiles(path) => storage.list(&path).map(Reply::Files),
                        Task::CreateFile(path, text) => {
                            storage.create_file(&path, &text).map(|()| Reply::Unit)
                        }
                        Task::MakeDirectory(path) => {
                            storage.make_directory(&path).map(|()| Reply::Unit)
                        }
                        Task::RemoveDirectory(path) => {
                            storage.remove_directory(&path).map(|()| Reply::Unit)
                        }
                        Task::Database(command) => {
                            database::execute(storage, database, command, scope.as_ref())
                        }
                        _ => unreachable!("non-disk tasks use separate workers"),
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
            cancellation: None,
        })
    }

    pub(super) fn pending_io(&self) -> bool {
        Arc::strong_count(&self.disk_pending) > 1
    }

    pub(super) fn monitor(
        &self,
        start: impl FnOnce(&Storage) -> Outcome<notify::RecommendedWatcher> + Send + 'static,
    ) -> Outcome<Receiver<Outcome<notify::RecommendedWatcher>>> {
        let storage = self.storage.clone();
        self.disk.lock().map_err(|_| disconnected())?.post(
            "glui-storage",
            self.wakeup.clone(),
            || Disk::new(storage),
            move |disk| Some(start(&disk.storage)),
        )
    }

    pub(super) fn watch(&mut self, path: Arc<str>) -> Outcome<Receiver<Outcome<Option<Stamp>>>> {
        let storage = self.storage.clone();
        self.disk.lock().map_err(|_| disconnected())?.post(
            "glui-storage",
            self.wakeup.clone(),
            || Disk::new(storage),
            move |Disk { storage, .. }| {
                Some(storage.claim().and_then(|_lease| storage.stamp(&path)))
            },
        )
    }

    pub(super) fn network_available(&self) -> bool {
        HTTP_ACTIVE.load(Ordering::Acquire) < HTTP_CONCURRENCY
    }

    pub(super) fn http(
        &self,
        request: Request,
        deadline: Instant,
        scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<Http> {
        let request = http_request(request)?;
        let timeout = deadline.saturating_duration_since(Instant::now());
        if timeout.is_zero() {
            return Err(Error::Timeout);
        }
        // ureq shutdown interrupts every clone. Lease agents exclusively and
        // return them to the pool only after consuming a completed response.
        let slot = platform::Slot::claim(&HTTP_ACTIVE, HTTP_CONCURRENCY)?;
        let local = request.uri().host().is_some_and(|host| {
            host.eq_ignore_ascii_case("localhost")
                || host
                    .trim_matches(['[', ']'])
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
        });
        let agent = {
            let mut idle = self.idle_http.lock().map_err(|_| disconnected())?;
            idle.iter()
                .position(|(direct, _)| *direct == local)
                .map(|index| idle.swap_remove(index).1)
        }
        .unwrap_or_else(|| {
            let mut config = ureq::Agent::config_builder()
                .http_status_as_error(false)
                .allow_non_standard_methods(true)
                .max_redirects(0)
                .max_redirects_will_error(false)
                .max_response_header_size(super::MAX_EVENT_DATA);
            if local {
                config = config.proxy(None);
            }
            ureq::Agent::new_with_config(config.build())
        });
        let request = agent
            .configure_request(request)
            .timeout_global(Some(timeout))
            .build();
        let worker_agent = agent.clone();
        let wakeup = self.wakeup.clone();
        let (tx, rx) = mpsc::channel();
        let scope = scope.cloned();
        thread::Builder::new()
            .name("glui-http".into())
            .spawn(move || {
                if !cancelled(scope.as_ref()) {
                    let reply = http(&worker_agent, request).map(Reply::Http);
                    drop(slot);
                    let _ = tx.send(reply);
                    wakeup.wake();
                }
            })?;
        Ok(Http {
            agent: Some(agent),
            local,
            idle: self.idle_http.clone(),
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
        Task::ReadClipboard => {
            let text = clipboard.get_text().map_err(error)?;
            if text.len() > MAX_CLIPBOARD {
                return Err(Error::Clipboard(
                    "clipboard text exceeds the size limit".into(),
                ));
            }
            Ok(Reply::Text(text))
        }
        Task::WriteClipboard(text) => clipboard
            .set_text(text)
            .map(|()| Reply::Unit)
            .map_err(error),
        _ => unreachable!("only clipboard operations reach this lane"),
    }
}

pub(super) fn disconnected() -> Error {
    Error::Io("the effect worker stopped before returning a result".into())
}

pub(super) struct Http {
    agent: Option<ureq::Agent>,
    local: bool,
    idle: Arc<Mutex<Vec<(bool, ureq::Agent)>>>,
    pub(super) rx: Receiver<Outcome<Reply>>,
}

impl Http {
    pub(super) fn recycle(&mut self) {
        if let Ok(mut idle) = self.idle.lock()
            && idle.len() < HTTP_CONCURRENCY
            && let Some(agent) = self.agent.take()
        {
            idle.push((self.local, agent));
        }
    }
}

impl Drop for Http {
    fn drop(&mut self) {
        if let Some(agent) = self.agent.take() {
            agent.shutdown();
        }
    }
}

fn http_request(request: Request) -> Outcome<ureq::http::Request<String>> {
    let url = platform::http_url(&request.url)?;
    let mut builder = ureq::http::Request::builder()
        .method(request.method.as_str())
        .uri(url.as_str());
    for (name, value) in request.headers {
        builder = builder.header(name, value);
    }
    builder
        .body(request.body)
        .map_err(|_| Error::InvalidRequest("invalid HTTP method, URL, or header".into()))
}

fn http(agent: &ureq::Agent, request: ureq::http::Request<String>) -> Outcome<Response> {
    let network_error = |error: ureq::Error| match &error {
        ureq::Error::Timeout(_) => Error::Timeout,
        ureq::Error::Io(io) if io.kind() == io::ErrorKind::TimedOut => Error::Timeout,
        _ => Error::Network("HTTP transport or response decoding failed".into()),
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
        .limit(MAX_HTTP_BODY as u64)
        .read_to_string()
        .map_err(network_error)?;
    Ok(Response {
        status,
        headers,
        body,
    })
}
