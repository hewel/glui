use crate::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail, ensure};
use glui_bytecode::abi::Subscription;
use glui_vm::{Value, Vm};

use super::backend::{
    EffectBackend, Error, FileChange, MonitorLease, Outcome, Resume, Stamp, StreamEvent, StreamRx,
    file_path,
};
use super::{Delivery, MAX_DEPTH, WORKER_POLL, platform_event_name, saturating_add, variant};
use super::{HostEvent, HostStream, host::HostAccess};
use super::{Permissions, ScopePath, StreamBudget, WindowMessage, job, reply};

const FILE_POLL: Duration = Duration::from_millis(250);
pub const MAX_SUBSCRIPTIONS: usize = 256;

#[derive(Default)]
pub struct Subscriptions {
    entries: Vec<Entry>,
    monitor: Option<Monitor>,
    poll_start: usize,
    pub background: bool,
}

pub struct PreparedSubscriptions(Vec<Entry>);

impl PreparedSubscriptions {
    pub(super) fn authorize(&mut self, access: &HostAccess) {
        for entry in &mut self.0 {
            if let Source::Host(_, source) = &mut entry.source {
                source.allowed = access.allows(source.authority());
            }
        }
    }
}

struct Entry {
    scope: ScopePath,
    source: Source,
    handler: Value,
}

enum Source {
    Host(Arc<str>, Box<HostSource>),
    Sse(Arc<str>, Box<EventSource>),
    Every(Duration, Instant),
    File(Arc<str>, Watch),
    Resize,
    Focus,
    Key(String),
    Keys,
    Background,
    Open,
    Close,
    Theme,
    Platform(String),
    WindowMessage(String),
    Frame,
}

#[derive(Eq, Hash, PartialEq)]
enum Key {
    Every(Duration),
    File(Arc<str>),
}

enum Progress {
    Every(Instant),
    File(Watch),
}

struct HostSource {
    generation: Option<u64>,
    name: String,
    config: Vec<u8>,
    allowed: bool,
    state: HostState,
}

enum HostState {
    Staged,
    Live(HostStream),
    Failed(Error),
    Stopped,
}

impl HostSource {
    fn authority(&self) -> &str {
        self.name.strip_prefix("surface:").unwrap_or(&self.name)
    }
    fn start(&mut self, backend: &dyn EffectBackend) {
        if !matches!(self.state, HostState::Staged) {
            return;
        }
        self.state = if !self.allowed {
            HostState::Failed(Error::PermissionDenied)
        } else if self.name.starts_with("surface:") {
            HostState::Staged
        } else {
            match backend.host_stream(&self.name, &self.config, None) {
                Ok(stream) => HostState::Live(stream),
                Err(error) => HostState::Failed(error.bounded()),
            }
        };
    }

    fn poll(&mut self, budget: &mut StreamBudget) -> Option<HostEvent> {
        let event = match &self.state {
            HostState::Live(stream) => stream.poll_next(budget)?,
            HostState::Failed(error) => HostEvent::Failed(error.clone()),
            _ => return None,
        };
        if matches!(event, HostEvent::End | HostEvent::Failed(_)) {
            self.state = HostState::Stopped;
        }
        Some(event)
    }
}

struct EventSource {
    config: Outcome<(super::backend::Request, Resume)>,
    state: Connection,
}

enum Connection {
    Staged,
    Live(StreamRx),
    Waiting(Instant, Resume),
    Pending(StreamEvent),
    Stopped,
}

impl EventSource {
    fn start(&mut self, backend: &dyn EffectBackend) {
        let resume = match &self.state {
            Connection::Staged => None,
            Connection::Waiting(_, resume) => Some(resume),
            _ => return,
        };
        let (request, initial) = match &self.config {
            Ok(config) => config,
            Err(error) => {
                self.state = Connection::Pending(StreamEvent::Terminal(Err(error.clone())));
                return;
            }
        };
        let cursor = resume.unwrap_or(initial);
        let mut request = request.clone();
        request.headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("last-event-id") && !name.eq_ignore_ascii_case("accept")
        });
        request
            .headers
            .push(("accept".into(), "text/event-stream".into()));
        if !cursor.id.is_empty() {
            request
                .headers
                .push(("last-event-id".into(), cursor.id.clone()));
        }
        let resume = cursor.normalized();
        let rx = backend.receive(
            request,
            glui_bytecode::abi::StreamFormat::Sse,
            Some(resume),
            None,
        );
        self.state = match rx {
            Ok(rx) => Connection::Live(rx),
            // During a hot reload the outgoing VM may still hold every slot.
            Err(error @ Error::Platform(_)) => {
                Connection::Pending(StreamEvent::Reconnect(cursor.normalized(), error))
            }
            Err(error) => Connection::Pending(StreamEvent::Terminal(Err(error))),
        };
    }

    fn poll(
        &mut self,
        backend: &dyn EffectBackend,
        now: Instant,
        budget: &mut StreamBudget,
    ) -> Option<StreamEvent> {
        if matches!(self.state, Connection::Waiting(at, _) if now >= at) {
            self.start(backend);
        }
        let mut item = match &self.state {
            Connection::Live(rx) => rx.poll_next(budget)?,
            Connection::Pending(_) => {
                let Connection::Pending(item) =
                    std::mem::replace(&mut self.state, Connection::Stopped)
                else {
                    unreachable!()
                };
                item
            }
            _ => return None,
        };
        match &mut item {
            StreamEvent::Reconnect(resume, _) => {
                self.state = Connection::Waiting(
                    now + resume.delay(),
                    Resume {
                        id: std::mem::take(&mut resume.id),
                        ms: resume.ms,
                    },
                );
            }
            StreamEvent::Terminal(_) => self.state = Connection::Stopped,
            _ => (),
        }
        Some(item)
    }

    fn deadline(&self, now: Instant) -> Option<Instant> {
        match &self.state {
            Connection::Live(rx) => rx.deadline(now),
            Connection::Waiting(at, _) => Some(*at),
            Connection::Pending(_) => Some(now),
            Connection::Stopped | Connection::Staged => None,
        }
    }
}

struct Watch {
    next: Option<Instant>,
    last: Option<Option<Stamp>>,
    rx: Option<Receiver<Outcome<Option<Stamp>>>>,
}

impl Subscriptions {
    pub fn prepare_subscriptions(
        value: &Value,
        now: Instant,
        permissions: Permissions,
    ) -> Result<PreparedSubscriptions> {
        let mut entries = Vec::new();
        let budget = job::Budget {
            nodes: MAX_SUBSCRIPTIONS.into(),
            bytes: super::MAX_PENDING_BYTES.into(),
        };
        flatten(
            value,
            now,
            &mut entries,
            0,
            &budget,
            permissions,
            &mut Vec::new(),
        )?;
        // Validate before moving any live generation. Unlike timers and file
        // watches, an EventSource has exactly one owner, never an occurrence.
        let mut keys = HashSet::new();
        for entry in &entries {
            if let Source::Host(key, _) = &entry.source {
                ensure!(
                    keys.insert((&entry.scope, key, Subscription::Host as u16)),
                    "duplicate host subscription key: {key}"
                );
            }
            if let Source::Sse(key, _) = &entry.source {
                ensure!(
                    keys.insert((&entry.scope, key, Subscription::Sse as u16)),
                    "duplicate SSE subscription key: {key}"
                );
            }
        }
        Ok(PreparedSubscriptions(entries))
    }

    pub fn commit_subscriptions(
        &mut self,
        PreparedSubscriptions(mut entries): PreparedSubscriptions,
        mut backend: Option<&mut dyn EffectBackend>,
    ) {
        let now = Instant::now();
        if !entries
            .iter()
            .any(|entry| matches!(entry.source, Source::File(..)))
        {
            self.monitor = None;
        } else if let Some(backend) = backend.as_deref_mut() {
            self.monitor.get_or_insert_with(|| Monitor::start(backend));
        }
        // Match repeating sources by identity and occurrence. Callbacks may capture a
        // new model, but re-rendering must not keep resetting the timer or baseline.
        let mut previous = HashMap::<(ScopePath, Key), VecDeque<Progress>>::new();
        let mut sources = HashMap::new();
        let mut hosts = HashMap::new();
        for entry in self.entries.drain(..) {
            let (key, progress) = match entry.source {
                Source::Host(key, source) => {
                    hosts.insert((entry.scope, key), source);
                    continue;
                }
                Source::Sse(key, source) => {
                    sources.insert((entry.scope, key), source);
                    continue;
                }
                Source::Every(interval, next) => (Key::Every(interval), Progress::Every(next)),
                Source::File(path, watch) => (Key::File(path), Progress::File(watch)),
                _ => continue,
            };
            previous
                .entry((entry.scope, key))
                .or_default()
                .push_back(progress);
        }
        for entry in &mut entries {
            match &mut entry.source {
                Source::Host(key, source) => {
                    if let Some(old) = hosts.remove(&(entry.scope.clone(), key.clone()))
                        && old.name == source.name
                        && old.config == source.config
                        && old.allowed == source.allowed
                    {
                        *source = old;
                    }
                }
                Source::Sse(key, source) => {
                    if let Some(old) = sources.remove(&(entry.scope.clone(), key.clone()))
                        && old.config == source.config
                    {
                        *source = old;
                    }
                }
                Source::Every(interval, next) => {
                    if let Some(Progress::Every(old)) = previous
                        .get_mut(&(entry.scope.clone(), Key::Every(*interval)))
                        .and_then(VecDeque::pop_front)
                    {
                        *next = old;
                    }
                }
                Source::File(path, watch) => {
                    if let Some(Progress::File(old)) = previous
                        .get_mut(&(entry.scope.clone(), Key::File(path.clone())))
                        .and_then(VecDeque::pop_front)
                    {
                        *watch = old;
                    } else if let Some(backend) = backend.as_deref_mut() {
                        watch.start(backend, path, now);
                    }
                }
                _ => (),
            }
        }
        // Return all replaced/removed slots before claiming any new ones.
        drop(sources);
        drop(hosts);
        if let Some(backend) = backend {
            for entry in &mut entries {
                if let Source::Host(_, source) = &mut entry.source {
                    source.start(backend);
                }
                if let Source::Sse(_, source) = &mut entry.source
                    && matches!(source.state, Connection::Staged)
                {
                    source.start(backend);
                }
            }
        }
        self.entries = entries;
        if self.poll_start >= self.entries.len() {
            self.poll_start = 0;
        }
    }

    pub fn start_watches(&mut self, backend: &mut dyn EffectBackend) {
        let now = Instant::now();
        for entry in &mut self.entries {
            if let Source::Host(_, source) = &mut entry.source {
                source.start(backend);
            }
            if let Source::Sse(_, source) = &mut entry.source {
                source.start(backend);
            }
            if let Source::File(path, watch) = &mut entry.source {
                self.monitor.get_or_insert_with(|| Monitor::start(backend));
                watch.start(backend, path, now);
            }
        }
    }

    pub(in crate::app) fn bind_surfaces(
        &mut self,
        registry: &crate::app::surfaces::SurfaceRegistry,
    ) {
        for entry in &mut self.entries {
            if let Source::Host(key, source) = &mut entry.source
                && source.allowed
                && let Some(kind) = source.name.strip_prefix("surface:")
            {
                match registry.route(kind, key, source.generation) {
                    Some((generation, Some(stream))) => {
                        source.generation = Some(generation);
                        source.state = HostState::Live(stream);
                    }
                    Some((_, None)) => (),
                    None => {
                        source.generation = None;
                        source.state = HostState::Staged;
                    }
                }
            }
        }
    }
    pub(super) fn revoke_hosts(&mut self, access: &HostAccess) {
        for entry in &mut self.entries {
            if let Source::Host(_, source) = &mut entry.source
                && source.allowed
                && !access.allows(source.authority())
            {
                source.allowed = false;
                source.state = HostState::Stopped;
            }
        }
    }

    pub fn revoke_network(&mut self) {
        for entry in &mut self.entries {
            if let Source::Sse(_, source) = &mut entry.source {
                source.config = Err(Error::PermissionDenied);
                source.state =
                    Connection::Pending(StreamEvent::Terminal(Err(Error::PermissionDenied)));
            }
        }
    }

    pub fn drop_files(&mut self) {
        self.monitor = None;
        self.entries
            .retain(|entry| !matches!(entry.source, Source::File(..)));
        self.poll_start = 0;
    }

    pub fn has_frame(&self) -> bool {
        self.entries
            .iter()
            .any(|e| matches!(e.source, Source::Frame))
    }

    pub fn frame(&self, vm: &mut Vm, elapsed: Duration) -> Result<Vec<Value>> {
        let ms = i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX);
        let mut messages = Vec::new();
        self.publish(vm, Event::Frame(ms), &mut messages)?;
        Ok(messages)
    }

    pub fn window_message(&self, vm: &mut Vm, message: &WindowMessage) -> Result<Vec<Value>> {
        let mut args = None;
        self.entries
            .iter()
            .filter(|entry| {
                matches!(&entry.source, Source::WindowMessage(expected) if expected == &message.channel)
            })
            .map(|entry| {
                let (sender, payload) = args.get_or_insert_with(|| {
                    (Value::string(&message.sender), Value::string(&message.payload))
                });
                vm.apply(&entry.handler, &[sender, payload])
            })
            .collect()
    }

    pub fn platform(&self, vm: &mut Vm, name: &str, data: &str) -> Result<Vec<Value>> {
        let mut text = None;
        self.entries
            .iter()
            .filter_map(
                |Entry {
                     source, handler, ..
                 }| {
                    if matches!(source, Source::Platform(expected) if expected == name) {
                        Some(
                            vm.apply(handler, &[text.get_or_insert_with(|| Value::string(data))])
                                .context("running platform subscription callback"),
                        )
                    } else {
                        None
                    }
                },
            )
            .collect()
    }

    pub fn poll(
        &mut self,
        backend: &mut dyn EffectBackend,
        now: Instant,
        budget: &mut StreamBudget,
    ) -> Option<Delivery> {
        let fallback = self
            .monitor
            .as_mut()
            .is_some_and(|monitor| monitor.drain(&mut self.entries, now));
        let count = self.entries.len();
        for index in (self.poll_start..count).chain(0..self.poll_start) {
            let entry = &mut self.entries[index];
            let data = match &mut entry.source {
                Source::Host(_, source) => {
                    let Some(item) = source.poll(budget) else {
                        continue;
                    };
                    self.poll_start = (index + 1) % count;
                    return Some(Delivery::Response(
                        entry.handler.clone(),
                        reply::host_value(item),
                    ));
                }
                Source::Sse(_, source) => {
                    let Some(item) = source.poll(backend, now, budget) else {
                        continue;
                    };
                    self.poll_start = (index + 1) % count;
                    return Some(Delivery::Response(
                        entry.handler.clone(),
                        reply::stream_value(item, true),
                    ));
                }
                Source::Every(interval, next) if now >= *next => {
                    *next = saturating_add(now, *interval);
                    let epoch_ms =
                        |elapsed: Duration| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX);
                    let time = SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map_or_else(|before| -epoch_ms(before.duration()), epoch_ms);
                    Value::Int(time)
                }
                Source::File(path, watch) => {
                    if !watch.poll(backend, path, now, fallback) {
                        continue;
                    }
                    Value::string(path.as_ref())
                }
                _ => continue,
            };
            self.poll_start = (index + 1) % count;
            return Some(Delivery::Invoke(entry.handler.clone(), data));
        }
        None
    }

    pub fn headless_deadline(&self, backend: &dyn EffectBackend, now: Instant) -> Option<Instant> {
        // Without a native proxy, bound the wait for hints, not filesystem reads.
        (self.monitor.is_some() && !backend.wakeup().installed()).then_some(now + WORKER_POLL)
    }

    pub fn deadline(&self, now: Instant) -> Option<Instant> {
        self.entries
            .iter()
            .filter_map(|entry| match &entry.source {
                Source::Host(_, source) => match &source.state {
                    HostState::Live(stream) => stream.deadline(now),
                    HostState::Failed(_) => Some(now),
                    _ => None,
                },
                Source::Sse(_, source) => source.deadline(now),
                Source::Every(_, next) => Some(*next),
                Source::File(_, watch) if watch.rx.is_some() => Some(now + WORKER_POLL),
                Source::File(_, watch) => watch.next,
                _ => None,
            })
            .min()
    }

    pub fn event(&mut self, vm: &mut Vm, name: &str, data: &str) -> Result<Vec<Value>> {
        let mut messages = Vec::new();
        match name {
            "open" => self.publish(vm, Event::Open, &mut messages)?,
            "close" => self.publish(vm, Event::Close, &mut messages)?,
            "theme" => self.publish(vm, Event::Theme(data), &mut messages)?,
            "key" => self.publish(vm, Event::Key(data), &mut messages)?,
            "resize" => {
                let (width, height) = data
                    .split_once(',')
                    .context("expected resize width,height")?;
                self.publish(
                    vm,
                    Event::Resize(width.parse()?, height.parse()?),
                    &mut messages,
                )?;
            }
            "focus" => {
                let focused = data.parse()?;
                self.publish(vm, Event::Focus(focused), &mut messages)?;
                self.set_background(vm, !focused, &mut messages)?;
            }
            "background" => self.set_background(vm, data.parse()?, &mut messages)?,
            _ => (),
        }
        Ok(messages)
    }

    fn set_background(
        &mut self,
        vm: &mut Vm,
        background: bool,
        messages: &mut Vec<Value>,
    ) -> Result<()> {
        if self.background != background {
            self.background = background;
            self.publish(vm, Event::Background(background), messages)?;
        }
        Ok(())
    }

    fn publish(&self, vm: &mut Vm, event: Event<'_>, messages: &mut Vec<Value>) -> Result<()> {
        let mut text = None;
        for Entry {
            source, handler, ..
        } in &self.entries
        {
            let message = match (source, event) {
                (Source::Open, Event::Open) | (Source::Close, Event::Close) => handler.clone(),
                (Source::Frame, Event::Frame(ms)) => vm.apply(handler, &[&Value::Int(ms)])?,
                (Source::Key(expected), Event::Key(key)) if expected == key => handler.clone(),
                (Source::Resize, Event::Resize(w, h)) => {
                    vm.apply(handler, &[&Value::Int(w), &Value::Int(h)])?
                }
                (Source::Focus, Event::Focus(f)) | (Source::Background, Event::Background(f)) => {
                    vm.apply(handler, &[&Value::Bool(f)])?
                }
                (Source::Keys, Event::Key(data)) | (Source::Theme, Event::Theme(data)) => {
                    vm.apply(handler, &[text.get_or_insert_with(|| Value::string(data))])?
                }
                _ => continue,
            };
            messages.push(message);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Event<'a> {
    Resize(i64, i64),
    Focus(bool),
    Key(&'a str),
    Background(bool),
    Open,
    Close,
    Theme(&'a str),
    Frame(i64),
}

struct Monitor {
    pending: Option<Receiver<Outcome<MonitorLease>>>,
    watcher: Option<MonitorLease>,
    changes: Arc<Mutex<FileChange>>,
}

impl Monitor {
    fn start(backend: &dyn EffectBackend) -> Self {
        let changes = Arc::new(Mutex::new(FileChange::default()));
        let pending = backend.monitor(changes.clone()).ok();
        Self {
            pending,
            watcher: None,
            changes,
        }
    }

    fn drain(&mut self, entries: &mut [Entry], now: Instant) -> bool {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => return false,
                Ok(Ok(watcher)) => self.watcher = Some(watcher),
                _ => {
                    for entry in entries.iter_mut() {
                        if let Source::File(_, watch) = &mut entry.source {
                            watch.next.get_or_insert(now + FILE_POLL);
                        }
                    }
                }
            }
            self.pending = None;
        }
        if self.watcher.is_none() {
            return true;
        }
        let mut dirty = self.changes.lock().unwrap();
        if dirty.all || !dirty.paths.is_empty() {
            for entry in entries {
                if let Source::File(path, watch) = &mut entry.source
                    && (dirty.all
                        || Path::new(path.as_ref())
                            .ancestors()
                            .any(|p| dirty.paths.contains(p)))
                {
                    watch.next = Some(now);
                }
            }
            dirty.paths.clear();
            dirty.all = false;
        }
        false
    }
}

impl Watch {
    fn start(&mut self, backend: &mut dyn EffectBackend, path: &Arc<str>, now: Instant) {
        self.rx = backend.watch(path.clone()).ok();
        self.next = self.rx.is_none().then_some(now + WORKER_POLL);
    }

    fn poll(
        &mut self,
        backend: &mut dyn EffectBackend,
        path: &Arc<str>,
        now: Instant,
        fallback: bool,
    ) -> bool {
        if let Some(rx) = &self.rx {
            let stamp = match rx.try_recv() {
                Ok(Ok(stamp)) => Some(stamp),
                Ok(Err(super::backend::Error::InvalidPath)) => Some(None),
                Ok(Err(_)) | Err(TryRecvError::Disconnected) => None,
                Err(TryRecvError::Empty) => return false,
            };
            self.rx = None;
            if fallback {
                self.next.get_or_insert(now + FILE_POLL);
            }
            if let Some(stamp) = stamp {
                let changed = self.last.as_ref().is_some_and(|last| *last != stamp);
                self.last = Some(stamp);
                return changed;
            }
        } else if self.next.is_some_and(|next| now >= next) {
            self.start(backend, path, now);
        }
        false
    }
}

fn flatten(
    value: &Value,
    now: Instant,
    entries: &mut Vec<Entry>,
    depth: usize,
    budget: &job::Budget,
    permissions: Permissions,
    scope: &mut ScopePath,
) -> Result<()> {
    ensure!(
        depth < MAX_DEPTH && budget.nodes.get() > 0,
        "subscription tree exceeds the size limit"
    );
    budget.nodes.set(budget.nodes.get() - 1);
    let (tag, fields) = variant(value)?;
    let Some(tag) = Subscription::get(tag) else {
        bail!("invalid Subscription constructor {tag}/{}", fields.len())
    };
    let callback = |v: &Value| {
        ensure!(
            matches!(v, Value::Closure(_)),
            "expected a subscription callback"
        );
        Ok(v.clone())
    };
    let (source, handler) = match (tag, fields) {
        (Subscription::None, []) => return Ok(()),
        (Subscription::Batch, [children]) => {
            for child in children.list_iter()? {
                flatten(child, now, entries, depth + 1, budget, permissions, scope)?;
            }
            return Ok(());
        }
        (Subscription::Host, [key, name, Value::BitArray(bits), then]) => {
            let (key, name) = (key.text()?, name.text()?);
            ensure!(
                key.len().max(name.len()) <= super::MAX_EVENT_DATA,
                "host key or source exceeds the size limit"
            );
            budget.reserve(key.len() + name.len() + bits.len() / 8)?;
            let config = bits
                .to_bytes_bounded(glui_vm::JSON_BYTE_LIMIT)
                .context("expected bounded whole bytes for host config")?;
            ensure!(
                !name.starts_with("surface:") || config.is_empty(),
                "surface subscription config must be empty"
            );
            (
                Source::Host(
                    key.into(),
                    Box::new(HostSource {
                        generation: None,
                        name: name.into(),
                        config,
                        allowed: false,
                        state: HostState::Staged,
                    }),
                ),
                callback(then)?,
            )
        }
        (Subscription::Sse, [key, source, then]) => {
            let key = key.text()?;
            ensure!(
                key.len() <= super::MAX_EVENT_DATA,
                "SSE key exceeds the size limit"
            );
            let config = if permissions.allows("network") {
                job::event_source(source, budget)
            } else {
                Err(Error::PermissionDenied)
            };
            (
                Source::Sse(
                    key.into(),
                    Box::new(EventSource {
                        config,
                        state: Connection::Staged,
                    }),
                ),
                callback(then)?,
            )
        }
        (Subscription::Every, [ms, then]) => {
            let interval = Duration::from_millis(ms.int()?.max(1) as u64);
            (
                Source::Every(interval, saturating_add(now, interval)),
                callback(then)?,
            )
        }
        (Subscription::File, [path, then]) => {
            let path = path.text()?;
            let then = callback(then)?;
            if !permissions.allows("filesystem") {
                return Ok(());
            }
            ensure!(file_path(path), "expected a safe relative file watch path");
            (
                Source::File(
                    path.into(),
                    Watch {
                        next: Some(now),
                        last: None,
                        rx: None,
                    },
                ),
                then,
            )
        }
        (Subscription::Resize, [then]) => (Source::Resize, callback(then)?),
        (Subscription::Focus, [then]) => (Source::Focus, callback(then)?),
        (Subscription::Key, [key, message]) => {
            let key = key.text()?;
            ensure!(key.len() <= 64, "subscription key exceeds the size limit");
            (Source::Key(key.to_owned()), message.clone())
        }
        (Subscription::Keys, [then]) => (Source::Keys, callback(then)?),
        (Subscription::Background, [then]) => (Source::Background, callback(then)?),
        (Subscription::Open, [message]) => (Source::Open, message.clone()),
        (Subscription::Close, [message]) => (Source::Close, message.clone()),
        (Subscription::Theme, [then]) => (Source::Theme, callback(then)?),
        (Subscription::Platform, [name, then]) => {
            let name = name.text()?;
            ensure!(
                platform_event_name(name),
                "invalid platform subscription name"
            );
            (Source::Platform(name.to_owned()), callback(then)?)
        }
        (Subscription::Frame, [then]) => (Source::Frame, callback(then)?),
        (Subscription::Scope, [owner, child]) => {
            let owner = owner.text()?;
            ensure!(
                owner.len() <= super::MAX_EVENT_DATA,
                "subscription scope exceeds the size limit"
            );
            scope.push(owner.into());
            flatten(child, now, entries, depth + 1, budget, permissions, scope)?;
            scope.pop();
            return Ok(());
        }
        (Subscription::WindowMessage, [channel, then]) => {
            let channel = channel.text()?;
            ensure!(
                crate::app::input::valid_key(channel),
                "invalid window message channel"
            );
            (Source::WindowMessage(channel.to_owned()), callback(then)?)
        }
        _ => bail!(
            "invalid Subscription constructor {}/{}",
            tag as u16,
            fields.len()
        ),
    };
    entries.push(Entry {
        source,
        handler,
        scope: scope.clone(),
    });
    Ok(())
}
