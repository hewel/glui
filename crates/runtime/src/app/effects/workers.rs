use crate::time::Instant;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use super::backend::*;
use super::subscriptions::MAX_SUBSCRIPTIONS;
use super::{HostRegistry, Storage};
use anyhow::{Result, ensure};
use notify::{RecommendedWatcher, Watcher};
use std::path::Path;
use std::sync::mpsc::TryRecvError;
pub(in crate::app) type NativeEffects = super::Effects<Workers>;
use super::{database, http, platform, stream};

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
        let (replies, rx) = mpsc::channel();
        self.enqueue(
            name,
            initial,
            Box::new(move |state| {
                if let Some(result) = action(state) {
                    let _ = replies.send(result);
                    wakeup.wake();
                }
            }),
        )?;
        Ok(rx)
    }

    fn enqueue(
        &mut self,
        name: &str,
        initial: impl FnOnce() -> State + Send + 'static,
        action: Action<State>,
    ) -> Outcome<()> {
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
        let (tx, _) = self.worker.as_ref().expect("worker started");
        tx.try_send(action).map_err(|err| match err {
            TrySendError::Full(_) => Error::Io("the effect queue is full".into()),
            TrySendError::Disconnected(_) => disconnected(),
        })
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
    pub(super) rx: Receiver<Outcome<HostReply>>,
    _disk: Option<Arc<()>>,
    cancellation: Option<Arc<Cancellation>>,
}

impl Pending {
    pub(super) fn interactive(
        rx: Receiver<Outcome<HostReply>>,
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

pub(super) fn short_cpu(run: Box<dyn FnOnce() + Send>) -> Outcome<()> {
    CPU.lock()
        .map_err(|_| disconnected())?
        .enqueue("glui-cpu", || (), Box::new(move |_| run()))
        .map_err(|error| match error {
            Error::Io(_) => Error::Platform("host busy: CPU queue full".into()),
            other => other,
        })
}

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

pub(in crate::app) struct Workers {
    pub(super) hosts: crate::HostRegistry,
    sidecars: Arc<Mutex<Lane<()>>>,
    pub(super) wakeup: Wakeup,
    pub(super) streams: Arc<stream::Backlog>,
    pub(super) idle_http: http::Pool,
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
    // cannot overtake work submitted by the old one. HostReply counts remain local.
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
}

impl EffectBackend for Workers {
    fn wakeup(&self) -> &Wakeup {
        &self.wakeup
    }

    fn receive(
        &self,
        request: Request,
        format: glui_bytecode::abi::StreamFormat,
        resume: Option<Resume>,
        scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<StreamRx> {
        let rx = self.start_stream(scope, move |agent, tx, token| {
            super::sse::receive(agent, tx, token, request, format, resume)
                .map(|()| StreamEvent::Terminal(Ok(())))
        })?;
        Ok(Box::new(rx))
    }

    fn transfer(&self, transfer: Transfer, scope: Option<&Arc<Cancellation>>) -> Outcome<StreamRx> {
        let storage = self.storage.clone();
        let rx = self.start_stream(scope, move |agent, tx, token| {
            transfer.run(&storage, agent, tx, token)
        })?;
        Ok(Box::new(rx))
    }

    fn host_endpoint(
        &self,
        module: &str,
        operation: &str,
        kind: super::PayloadKind,
    ) -> Outcome<super::EndpointSpec> {
        self.hosts.spec(module, operation, kind)
    }

    fn host_stream(
        &self,
        source: &str,
        config: &[u8],
        scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<super::HostStream> {
        self.hosts
            .stream(source, config, scope, self.wakeup.clone())
    }

    fn post(&mut self, task: HostRequest, scope: Option<&Arc<Cancellation>>) -> Outcome<RequestId> {
        let disk = match task {
            HostRequest::ReadClipboard | HostRequest::WriteClipboard(_) => {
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
                return Ok(Box::new(Pending::interactive(rx, cancellation)));
            }
            HostRequest::Sidecar(request) => {
                let cancellation = Cancellation::new(scope);
                let scope = cancellation.clone();
                let rx = self.sidecars.lock().map_err(|_| disconnected())?.post(
                    "glui-sidecar",
                    self.wakeup.clone(),
                    || (),
                    move |_| (!scope.cancelled()).then(|| request.run(&scope).map(HostReply::Text)),
                )?;
                return Ok(Box::new(Pending::interactive(rx, cancellation)));
            }
            HostRequest::Host(..) | HostRequest::HostBytes(..) => {
                return self.hosts.post(task, scope, self.wakeup.clone());
            }
            HostRequest::Compute(module) => {
                let cancellation = Cancellation::new(scope);
                let scope = cancellation.clone();
                let rx = CPU.lock().map_err(|_| disconnected())?.post(
                    "glui-cpu",
                    self.wakeup.clone(),
                    || (),
                    move |_| (!scope.cancelled()).then(|| (module.invoke)()),
                )?;
                return Ok(Box::new(Pending::interactive(rx, cancellation)));
            }
            HostRequest::Platform(command) => {
                return Ok(Box::new(platform::start(
                    command,
                    scope,
                    self.wakeup.clone(),
                )?));
            }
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
                        HostRequest::Read(local, path) => {
                            storage.read(local, &path).map(HostReply::Text)
                        }
                        HostRequest::Write(local, path, text) => {
                            storage.write(local, &path, &text).map(|()| HostReply::Unit)
                        }
                        HostRequest::Remove(local, path) => {
                            storage.remove(local, &path).map(|()| HostReply::Unit)
                        }
                        HostRequest::ListFiles(path) => storage.list(&path).map(HostReply::Files),
                        HostRequest::CreateFile(path, text) => {
                            storage.create_file(&path, &text).map(|()| HostReply::Unit)
                        }
                        HostRequest::MakeDirectory(path) => {
                            storage.make_directory(&path).map(|()| HostReply::Unit)
                        }
                        HostRequest::RemoveDirectory(path) => {
                            storage.remove_directory(&path).map(|()| HostReply::Unit)
                        }
                        HostRequest::Database(command) => {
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
        Ok(Box::new(Pending {
            rx,
            _disk: Some(self.disk_pending.clone()),
            cancellation: None,
        }))
    }

    fn pending_io(&self) -> bool {
        Arc::strong_count(&self.disk_pending) > 1
    }

    fn monitor(&self, changes: Arc<Mutex<FileChange>>) -> Outcome<Receiver<Outcome<MonitorLease>>> {
        let wakeup = self.wakeup.clone();
        let storage = self.storage.clone();
        self.disk.lock().map_err(|_| disconnected())?.post(
            "glui-storage",
            self.wakeup.clone(),
            || Disk::new(storage),
            move |disk| Some(start_monitor(&disk.storage, changes, wakeup)),
        )
    }

    fn watch(&mut self, path: Arc<str>) -> Outcome<Receiver<Outcome<Option<Stamp>>>> {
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

    fn network_available(&self) -> bool {
        HTTP_ACTIVE.load(Ordering::Acquire) < HTTP_CONCURRENCY
    }

    fn http(
        &self,
        request: Request,
        deadline: Instant,
        scope: Option<&Arc<Cancellation>>,
    ) -> Outcome<RequestId> {
        let slot = platform::Slot::claim(&HTTP_ACTIVE, HTTP_CONCURRENCY)?;
        let lease = self.idle_http.lease()?;
        let agent = lease.agent().clone();
        let wakeup = self.wakeup.clone();
        let (tx, rx) = mpsc::channel();
        let scope = scope.cloned();
        thread::Builder::new()
            .name("glui-http".into())
            .spawn(move || {
                if !cancelled(scope.as_ref()) {
                    let reply = http::send_request(
                        &agent,
                        request,
                        http::Timeout::Total(deadline),
                        scope.as_deref(),
                    )
                    .and_then(|(response, _, deadline)| {
                        http::read_text(response, deadline, scope.as_deref())
                    })
                    .map(HostReply::Http);
                    drop(slot);
                    let _ = tx.send(reply);
                    wakeup.wake();
                }
            })?;
        Ok(Box::new(Http { lease, rx }))
    }
}

fn access_clipboard(
    clipboard: &mut Option<arboard::Clipboard>,
    task: HostRequest,
) -> Outcome<HostReply> {
    let error = |error: arboard::Error| Error::Clipboard(error.to_string());
    if clipboard.is_none() {
        *clipboard = Some(arboard::Clipboard::new().map_err(error)?);
    }
    let clipboard = clipboard.as_mut().expect("clipboard initialized");
    match task {
        HostRequest::ReadClipboard => {
            let text = clipboard.get_text().map_err(error)?;
            if text.len() > MAX_CLIPBOARD {
                return Err(Error::Clipboard(
                    "clipboard text exceeds the size limit".into(),
                ));
            }
            Ok(HostReply::Text(text))
        }
        HostRequest::WriteClipboard(text) => clipboard
            .set_text(text)
            .map(|()| HostReply::Unit)
            .map_err(error),
        _ => unreachable!("only clipboard operations reach this lane"),
    }
}

pub(super) fn disconnected() -> Error {
    Error::Io("the effect worker stopped before returning a result".into())
}

pub(super) struct Http {
    lease: http::Lease,
    pub(super) rx: Receiver<Outcome<HostReply>>,
}

impl HostPoll for Pending {
    fn poll(&mut self) -> Option<Outcome<HostReply>> {
        try_reply(&self.rx)
    }
}

impl HostPoll for Http {
    fn poll(&mut self) -> Option<Outcome<HostReply>> {
        let reply = try_reply(&self.rx)?;
        if reply.is_ok() {
            self.lease.recycle(HTTP_CONCURRENCY);
        }
        Some(reply)
    }
}

pub(in crate::app) trait NativeExt: Sized {
    fn new(namespace: &str) -> Result<Self>;
    fn at(namespace: &str, data_dir: &Path) -> Result<Self>;
    fn hosts(&self) -> &HostRegistry;
    fn with_hosts(self, hosts: HostRegistry) -> Self;
    fn with_storage(storage: Storage) -> Result<Self>;
    fn with_workers(workers: Workers) -> Result<Self>;
    fn storage(&self) -> Arc<Storage>;
}
impl NativeExt for NativeEffects {
    fn new(namespace: &str) -> Result<Self> {
        Self::with_storage(Storage::new(namespace))
    }

    fn at(namespace: &str, data_dir: &Path) -> Result<Self> {
        Self::with_storage(Storage::at(namespace, Some(data_dir.to_owned())))
    }

    fn hosts(&self) -> &HostRegistry {
        &self.actions.backend.hosts
    }

    fn with_hosts(mut self, hosts: HostRegistry) -> Self {
        self.actions.backend.hosts = hosts;
        self
    }

    fn with_storage(storage: Storage) -> Result<Self> {
        Self::with_workers(Workers::new(storage))
    }

    fn with_workers(workers: Workers) -> Result<Self> {
        ensure!(
            component(&workers.storage.namespace),
            "invalid application data namespace"
        );
        Ok(Self::with_backend(workers))
    }
    fn storage(&self) -> Arc<Storage> {
        self.actions.backend.storage.clone()
    }
}
impl glui_runtime_core::app::AppBackend for Workers {
    fn surface_catalog(&self) -> crate::SurfaceCatalog {
        self.hosts.surfaces()
    }
    fn replacement(&self, namespace: &str) -> Result<Self> {
        ensure!(component(namespace), "invalid application data namespace");
        // Share service registrations, never the outgoing registry of live visuals.
        Ok(if self.storage.namespace == namespace {
            self.fork()
        } else {
            Self {
                hosts: self.hosts.clone(),
                wakeup: self.wakeup.clone(),
                ..Self::new(Storage::new(namespace))
            }
        })
    }
    fn files(&self) -> Option<Arc<dyn crate::resources::FileReader>> {
        Some(self.storage.clone())
    }
    fn preferences() -> crate::app::SystemPreferences {
        crate::app::access::preferences::current()
    }
    fn report(namespace: &str, error: &str) {
        crate::diagnostics::report(namespace, error)
    }
    fn export(app: &crate::app::App) -> Result<()> {
        crate::app::export_trace(app)
    }
}
use super::{sidecar::RunSidecar, transfer::RunTransfer};
fn try_reply(rx: &Receiver<Outcome<HostReply>>) -> Option<Outcome<HostReply>> {
    match rx.try_recv() {
        Ok(reply) => Some(reply),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err(disconnected())),
    }
}
fn start_monitor(
    storage: &Storage,
    hints: Arc<Mutex<FileChange>>,
    wakeup: Wakeup,
) -> Outcome<MonitorLease> {
    let root = storage.watch_root()?;
    let prefix = root.clone();
    let callback = move |event: notify::Result<notify::Event>| {
        let mut dirty = hints.lock().unwrap();
        let empty = !dirty.all && dirty.paths.is_empty();
        match event {
            Ok(event) if !event.need_rescan() => {
                if event.kind.is_access() {
                    return;
                }
                for path in event.paths {
                    let Ok(relative) = path.strip_prefix(&prefix) else {
                        continue;
                    };
                    if relative.as_os_str().is_empty() || dirty.paths.len() >= MAX_SUBSCRIPTIONS {
                        dirty.all = true;
                        break;
                    }
                    if relative
                        .iter()
                        .all(|part| part.to_str().is_some_and(component))
                    {
                        dirty.paths.insert(relative.to_owned());
                    }
                }
            }
            _ => dirty.all = true,
        }
        if empty && (dirty.all || !dirty.paths.is_empty()) {
            drop(dirty);
            wakeup.wake();
        }
    };
    let io = |err: notify::Error| Error::Io(err.to_string());
    let mut watcher = RecommendedWatcher::new(
        callback,
        notify::Config::default().with_follow_symlinks(false),
    )
    .map_err(io)?;
    watcher
        .watch(&root, notify::RecursiveMode::Recursive)
        .map_err(io)?;
    Ok(Box::new(watcher))
}
