use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::types::Value as SqlValue;
use ui_vm::{Value, Vm};

mod database;
mod markdown;
mod platform;
pub(crate) mod storage;
mod subscriptions;
#[cfg(test)]
mod tests;
mod workers;

pub(in crate::app) use storage::Storage;
use subscriptions::Subscriptions;
use workers::{Cancellation, Error, Http, Outcome, Pending, Reply, Request, Task, Workers};

const WORKER_POLL: Duration = Duration::from_millis(16);
const MAX_DEPTH: usize = 64;
const MAX_EFFECTS: usize = 2048;
const MAX_WINDOW_QUEUE: usize = 64;
const MAX_EVENT_DATA: usize = 64 * 1024;
const MAX_TEXT: usize = 16 * 1024 * 1024;
const MAX_PENDING_BYTES: usize = 64 * 1024 * 1024;

const PERMISSIONS: &[&str] = &[
    "filesystem",
    "network",
    "clipboard",
    "database",
    "notifications",
    "file_picker",
    "open_links",
    "menu",
    "tray",
    "global-shortcut",
    "file_drop",
];

#[derive(Clone, Copy)]
struct Permissions(u16);

impl Permissions {
    const LEGACY: Self = Self(0b111);

    fn bit(name: &str) -> u16 {
        PERMISSIONS
            .iter()
            .position(|permission| *permission == name)
            .map_or(0, |bit| 1 << bit)
    }

    fn allows(self, name: &str) -> bool {
        self.0 & Self::bit(name) != 0
    }
}

pub(in crate::app) struct Prepared(Job, usize);

struct Budget {
    nodes: Cell<usize>,
    bytes: Cell<usize>,
}

impl Budget {
    fn charge(&self, bytes: usize) -> Outcome<()> {
        let remaining = self
            .bytes
            .get()
            .checked_sub(bytes)
            .ok_or_else(|| Error::InvalidRequest("effect payload budget exceeded".into()))?;
        self.bytes.set(remaining);
        Ok(())
    }
}

pub(super) struct Effects {
    jobs: VecDeque<Prepared>,
    pending_bytes: usize,
    actions: Actions,
    subscriptions: Subscriptions,
    prefer_subscription: bool,
    messages: VecDeque<ScopedMessage<Value>>,
}

struct WindowCommand {
    name: String,
    data: String,
    scope: Option<Arc<Cancellation>>,
}

struct ScopedMessage<T> {
    payload: T,
    scope: Option<Arc<Cancellation>>,
}

struct Actions {
    workers: Workers,
    named: HashMap<String, Weak<Cancellation>>,
    focus: Option<String>,
    windows: VecDeque<WindowCommand>,
    window_errors: VecDeque<ScopedMessage<String>>,
    permissions: Permissions,
}

impl Effects {
    pub(super) fn new(namespace: &str) -> Result<Self> {
        Self::with_storage(Storage::new(namespace))
    }

    pub(super) fn at(namespace: &str, data_dir: &Path) -> Result<Self> {
        Self::with_storage(Storage::at(namespace, Some(data_dir.to_owned())))
    }

    pub(super) fn replacement(&self, namespace: &str) -> Result<Self> {
        let current = &self.actions.workers;
        let mut replacement = if current.storage.namespace == namespace {
            Self::with_workers(current.fork())?
        } else {
            Self::new(namespace)?
        };
        replacement.actions.permissions = self.actions.permissions;
        Ok(replacement)
    }

    pub(super) fn inherit_lifecycle(&mut self, previous: &Self) {
        self.subscriptions.background = previous.subscriptions.background;
    }

    fn with_storage(storage: Storage) -> Result<Self> {
        Self::with_workers(Workers::new(storage))
    }

    fn with_workers(workers: Workers) -> Result<Self> {
        ensure!(
            storage::component(&workers.storage.namespace),
            "invalid application data namespace"
        );
        Ok(Self {
            jobs: VecDeque::new(),
            pending_bytes: 0,
            actions: Actions {
                workers,
                named: HashMap::new(),
                focus: None,
                windows: VecDeque::new(),
                window_errors: VecDeque::new(),
                permissions: Permissions::LEGACY,
            },
            subscriptions: Subscriptions::default(),
            prefer_subscription: false,
            messages: VecDeque::new(),
        })
    }

    /// Set the app's capability manifest before running init or subscriptions.
    pub(super) fn set_permissions(&mut self, permissions: &[String]) {
        self.actions.permissions = Permissions(
            permissions
                .iter()
                .fold(0, |bits, name| bits | Permissions::bit(name)),
        );
        if !self.actions.permissions.allows("filesystem") {
            self.subscriptions.drop_files();
        }
    }

    pub(in crate::app) fn storage(&self) -> Arc<Storage> {
        self.actions.workers.storage.clone()
    }

    fn prune_finished(&mut self) {
        self.jobs.retain(|Prepared(job, bytes)| {
            if job.done() {
                self.pending_bytes -= bytes;
                false
            } else {
                true
            }
        });
    }

    pub(super) fn prepare(&mut self, effect: &Value) -> Result<Prepared> {
        self.prune_finished();
        let budget = Budget {
            nodes: Cell::new(MAX_EFFECTS),
            bytes: Cell::new(MAX_PENDING_BYTES),
        };
        let job = Job::decode(effect, 0, &budget, self.actions.permissions)?;
        let bytes = MAX_PENDING_BYTES - budget.bytes.get();
        if !self.has_room(bytes) {
            // Evaluate only commands that run before this update would wait.
            // Existing work stays intact until submit_prepared commits the update.
            let mut canceled_keys = Vec::new();
            if job.starts_pending(&mut canceled_keys, true) {
                let scopes: HashSet<_> = canceled_keys
                    .into_iter()
                    .filter_map(|key| self.actions.named.get(key).map(Weak::as_ptr))
                    .collect();
                let (jobs, reserved) = self
                    .jobs
                    .iter()
                    .filter(|Prepared(job, _)| !job.done_after_cancel(&scopes))
                    .fold((0, 0), |(count, size), Prepared(_, bytes)| {
                        (count + 1, size + bytes)
                    });
                ensure!(
                    jobs < MAX_EFFECTS && reserved + bytes <= MAX_PENDING_BYTES,
                    "too many pending effects"
                );
            }
        }
        Ok(Prepared(job, bytes))
    }

    fn has_room(&self, bytes: usize) -> bool {
        self.jobs.len() < MAX_EFFECTS && self.pending_bytes + bytes <= MAX_PENDING_BYTES
    }

    pub(super) fn submit_prepared(&mut self, prepared: Prepared) {
        self.enqueue(prepared, Instant::now());
    }

    /// Publish staged startup work only after its aggregate admission succeeds.
    pub(in crate::app) fn submit_startup(&mut self, staged: Vec<Prepared>) -> Result<()> {
        ensure!(
            self.jobs.is_empty(),
            "startup effects must precede pending work"
        );
        Self::validate_startup(&staged)?;
        for prepared in staged {
            self.submit_prepared(prepared);
        }
        Ok(())
    }

    /// Bound staged startup work without publishing any of its effects.
    pub(in crate::app) fn validate_startup(staged: &[Prepared]) -> Result<()> {
        ensure!(
            staged.len() <= MAX_EFFECTS
                && staged
                    .iter()
                    .try_fold(0_usize, |total, Prepared(_, bytes)| {
                        total
                            .checked_add(*bytes)
                            .filter(|total| *total <= MAX_PENDING_BYTES)
                    })
                    .is_some(),
            "startup effects exceed the queue budget"
        );
        Ok(())
    }

    #[cfg(test)]
    fn submit(&mut self, effect: &Value) -> Result<()> {
        let prepared = self.prepare(effect)?;
        self.submit_prepared(prepared);
        Ok(())
    }

    fn enqueue(&mut self, Prepared(mut job, bytes): Prepared, now: Instant) {
        self.actions
            .named
            .retain(|_, scope| scope.strong_count() != 0);
        job.prepare(&mut self.actions, now, None);
        if !job.done() {
            if !self.has_room(bytes) {
                self.prune_finished();
            }
            self.pending_bytes += bytes;
            self.jobs.push_back(Prepared(job, bytes));
        }
    }

    pub(super) fn subscribe(&mut self, subscriptions: &Value) -> Result<()> {
        self.subscriptions.replace(
            subscriptions,
            &mut self.actions.workers,
            Instant::now(),
            self.actions.permissions.allows("filesystem"),
        )
    }

    pub(super) fn poll(&mut self, vm: &mut Vm) -> Result<Option<Value>> {
        loop {
            while let Some(message) = self.messages.pop_front() {
                if !workers::cancelled(message.scope.as_ref()) {
                    return Ok(Some(message.payload));
                }
            }
            let Some(error) = self.actions.window_errors.pop_front() else {
                break;
            };
            if !workers::cancelled(error.scope.as_ref()) {
                let messages = self.platform("window_error", &error.payload, vm)?;
                self.messages
                    .extend(messages.into_iter().map(|payload| ScopedMessage {
                        payload,
                        scope: error.scope.clone(),
                    }));
            }
        }
        let now = Instant::now();
        if self.prefer_subscription
            && let Some(message) = self.subscriptions.poll(&mut self.actions.workers, now)
        {
            self.prefer_subscription = false;
            return message.deliver(vm).map(Some);
        }
        if let Some(message) = self.poll_job(now) {
            self.prefer_subscription = true;
            return message.deliver(vm).map(Some);
        }
        if !self.prefer_subscription
            && let Some(message) = self.subscriptions.poll(&mut self.actions.workers, now)
        {
            return message.deliver(vm).map(Some);
        }
        Ok(None)
    }

    fn poll_job(&mut self, now: Instant) -> Option<Delivery> {
        for _ in 0..self.jobs.len() {
            let Prepared(mut job, bytes) = self.jobs.pop_front().expect("known queue length");
            job.prepare(&mut self.actions, now, None);
            let result = job.take(now);
            if job.done() {
                self.pending_bytes -= bytes;
            } else {
                self.jobs.push_back(Prepared(job, bytes));
            }
            if result.is_some() {
                return result;
            }
        }
        None
    }

    pub(super) fn event(&mut self, vm: &mut Vm, name: &str, data: &str) -> Result<Vec<Value>> {
        self.subscriptions.event(vm, name, data)
    }

    pub(super) fn platform(&self, name: &str, data: &str, vm: &mut Vm) -> Result<Vec<Value>> {
        ensure!(
            platform_event_name(name) && data.len() <= MAX_EVENT_DATA,
            "invalid platform event name or payload"
        );
        let required = match name {
            "menu" | "menu_set" => Some("menu"),
            "tray" | "tray_set" | "tray_cleared" => Some("tray"),
            "global_shortcut" | "shortcut_registered" | "shortcut_unregistered" => {
                Some("global-shortcut")
            }
            "file_drop" => Some("file_drop"),
            _ => None,
        };
        if required.is_some_and(|permission| !self.actions.permissions.allows(permission)) {
            return Ok(Vec::new());
        }
        self.subscriptions.platform(vm, name, data)
    }

    pub(super) fn take_window(&mut self) -> Option<(String, String)> {
        while let Some(command) = self.actions.windows.pop_front() {
            if !workers::cancelled(command.scope.as_ref()) {
                return Some((command.name, command.data));
            }
        }
        None
    }

    pub(super) fn take_focus(&mut self) -> Option<String> {
        self.actions.focus.take()
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        let now = Instant::now();
        self.jobs
            .iter()
            .filter_map(|Prepared(job, _)| job.deadline(now))
            .chain(self.subscriptions.deadline(now))
            .chain(self.actions.focus.as_ref().map(|_| now))
            .chain(
                (!self.actions.windows.is_empty()
                    || !self.actions.window_errors.is_empty()
                    || !self.messages.is_empty())
                .then_some(now),
            )
            .chain(self.pending_io().then_some(now + WORKER_POLL))
            .min()
    }

    pub(super) fn is_idle(&self) -> bool {
        self.actions.focus.is_none()
            && self.actions.windows.is_empty()
            && self.actions.window_errors.is_empty()
            && self.messages.is_empty()
            && self.jobs.iter().all(|Prepared(job, _)| job.done())
            && !self.pending_io()
    }

    pub(super) fn pending_io(&self) -> bool {
        self.actions.workers.pending_io()
    }
}

impl Drop for Effects {
    fn drop(&mut self) {
        // Unnamed accepted disk operations still drain. A named operation is
        // scoped to this VM: abandon its callback and signal queued/active work.
        for scope in self.actions.named.values().filter_map(Weak::upgrade) {
            scope.cancel();
        }
    }
}

enum Job {
    Done,
    Batch(Vec<Job>),
    Sequence(VecDeque<Job>),
    Named(String, Box<Job>),
    Scoped(Arc<Cancellation>, Box<Job>),
    Cancel(String),
    Focus(String),
    Window(String, String),
    Send(Value),
    After(Duration, Value),
    Timer(Instant, Value),
    Post(Task, Value),
    Waiting(Pending, Value),
    Request(Request, Value, Option<Instant>),
    Http(Http, Value, Instant),
    Respond(Outcome<Reply>, Value),
}

impl Job {
    fn decode(
        value: &Value,
        depth: usize,
        budget: &Budget,
        permissions: Permissions,
    ) -> Result<Self> {
        let nodes = budget.nodes.get();
        ensure!(
            depth < MAX_DEPTH && nodes != 0,
            "effect tree exceeds the size limit"
        );
        budget.nodes.set(nodes - 1);
        let (tag, fields) = variant(value)?;
        let text = |v: &Value| -> Result<String> {
            let value = v.text()?;
            ensure!(
                value.len() <= MAX_EVENT_DATA,
                "effect identifier or window payload exceeds the size limit"
            );
            budget
                .charge(value.len())
                .map_err(|_| anyhow::anyhow!("effect payload budget exceeded"))?;
            Ok(value.to_owned())
        };
        let callback = |v: &Value| {
            ensure!(
                matches!(v, Value::Closure(_)),
                "expected an effect callback"
            );
            Ok(v.clone())
        };
        let post = |task: Outcome<Task>, then: &Value| -> Result<Self> {
            let then = callback(then)?;
            Ok(
                match task.and_then(|task| {
                    if task
                        .permission()
                        .is_some_and(|name| !permissions.allows(name))
                    {
                        return Err(Error::PermissionDenied);
                    }
                    budget.charge(task.reply_budget())?;
                    Ok(task)
                }) {
                    Ok(task) => Self::Post(task, then),
                    Err(error) => Self::Respond(Err(error), then),
                },
            )
        };
        let path = |v| limited(v, 4096, Error::InvalidPath, budget);
        let input = |v, max| {
            limited(
                v,
                max,
                Error::InvalidRequest("effect input exceeds the size limit".into()),
                budget,
            )
        };
        Ok(match (tag, fields) {
            (0, []) => Self::Done,
            (1, [children]) => Self::Batch(
                children
                    .list_iter()?
                    .map(|child| Self::decode(child, depth + 1, budget, permissions))
                    .collect::<Result<_>>()?,
            ),
            (2, [children]) => Self::Sequence(
                children
                    .list_iter()?
                    .map(|child| Self::decode(child, depth + 1, budget, permissions))
                    .collect::<Result<_>>()?,
            ),
            (3, [key, child]) => Self::Named(
                text(key)?,
                Box::new(Self::decode(child, depth + 1, budget, permissions)?),
            ),
            (4, [key]) => Self::Cancel(text(key)?),
            (5, [message]) => Self::Send(message.clone()),
            (6, [ms, message]) => Self::After(
                Duration::from_millis(ms.int()?.max(0) as u64),
                message.clone(),
            ),
            (7, [id]) => Self::Focus(text(id)?),
            (8, [request, then]) => {
                let then = callback(then)?;
                if !permissions.allows("network") {
                    return Ok(Self::Respond(Err(Error::PermissionDenied), then));
                }
                match decode_request(request, budget).and_then(|request| {
                    budget.charge(workers::MAX_HTTP_BODY + MAX_EVENT_DATA)?;
                    Ok(request)
                }) {
                    Ok(request) => Self::Request(request, then, None),
                    Err(error) => Self::Respond(Err(error), then),
                }
            }
            (9 | 12, [name, then]) => {
                post(path(name).map(|name| Task::Read(tag == 9, name)), then)?
            }
            (10 | 13, [name, body, then]) => post(
                (|| Ok(Task::Write(tag == 10, path(name)?, input(body, MAX_TEXT)?)))(),
                then,
            )?,
            (11 | 14, [name, then]) => {
                post(path(name).map(|name| Task::Remove(tag == 11, name)), then)?
            }
            (15, [then]) => post(Ok(Task::ReadClipboard), then)?,
            (16, [body, then]) => post(
                input(body, workers::MAX_CLIPBOARD).map(Task::WriteClipboard),
                then,
            )?,
            (17, [command, data]) => Self::Window(text(command)?, text(data)?),
            (18, [name, then]) => post(path(name).map(Task::ListFiles), then)?,
            (19, [name, body, then]) => post(
                (|| Ok(Task::CreateFile(path(name)?, input(body, MAX_TEXT)?)))(),
                then,
            )?,
            (20, [name, then]) => post(path(name).map(Task::MakeDirectory), then)?,
            (21, [name, then]) => post(path(name).map(Task::RemoveDirectory), then)?,
            (22 | 23, [name, sql, params, then]) => post(
                (|| {
                    Ok(Task::Database(database::Command {
                        name: limited(name, 255, Error::InvalidPath, budget)?,
                        sql: input(sql, database::MAX_SQL)?,
                        params: database::params(params, |bytes| budget.charge(bytes))?,
                        operation: if tag == 22 {
                            database::Operation::Execute
                        } else {
                            database::Operation::Query
                        },
                    }))
                })(),
                then,
            )?,
            (24, [name, sql, offset, limit, then]) => {
                let (offset, limit) = (offset.int()?, limit.int()?);
                post(
                    (|| {
                        Ok(Task::Database(database::Command {
                            name: limited(name, 255, Error::InvalidPath, budget)?,
                            sql: input(sql, database::MAX_SQL)?,
                            params: Vec::new(),
                            operation: database::Operation::Page { offset, limit },
                        }))
                    })(),
                    then,
                )?
            }
            (25, [title, body, then]) => post(
                (|| {
                    Ok(Task::Platform(platform::Command::Notify(
                        input(title, 256)?,
                        input(body, 4096)?,
                    )))
                })(),
                then,
            )?,
            (26, [then]) => post(Ok(Task::Platform(platform::Command::PickFile)), then)?,
            (27, [url, then]) => post(
                input(url, 8192).map(|url| Task::Platform(platform::Command::OpenLink(url))),
                then,
            )?,
            (28, [source, then]) => post(
                input(source, 128 * 1024).map(|source| {
                    Task::Compute(workers::Module::register(
                        source,
                        |text| markdown::parse(&text),
                        Reply::Text,
                        1024 * 1024,
                    ))
                }),
                then,
            )?,
            _ => bail!("invalid Effect constructor {tag}/{}", fields.len()),
        })
    }

    fn starts_pending<'a>(&'a self, canceled_keys: &mut Vec<&'a str>, credit: bool) -> bool {
        match self {
            Self::Done | Self::Focus(_) | Self::Window(..) => false,
            Self::Cancel(key) => {
                if credit {
                    canceled_keys.push(key);
                }
                false
            }
            Self::Named(key, child) => {
                if credit {
                    canceled_keys.push(key);
                }
                // A named child may cancel its own scope, suppressing later
                // descendants. Do not count their capacity as reclaimed.
                child.starts_pending(canceled_keys, false)
            }
            Self::Batch(children) => children.iter().fold(false, |pending, child| {
                child.starts_pending(canceled_keys, credit) || pending
            }),
            Self::Sequence(children) => children
                .iter()
                .any(|child| child.starts_pending(canceled_keys, credit)),
            _ => true,
        }
    }

    fn done_after_cancel(&self, scopes: &HashSet<*const Cancellation>) -> bool {
        match self {
            Self::Scoped(scope, child) => {
                scope.cancelled()
                    || scopes.contains(&Arc::as_ptr(scope))
                    || child.done_after_cancel(scopes)
            }
            Self::Batch(children) => children.iter().all(|child| child.done_after_cancel(scopes)),
            Self::Sequence(children) => {
                children.iter().all(|child| child.done_after_cancel(scopes))
            }
            _ => self.done(),
        }
    }

    fn done(&self) -> bool {
        match self {
            Self::Done => true,
            Self::Scoped(scope, child) => scope.cancelled() || child.done(),
            Self::Batch(children) => children.iter().all(Self::done),
            Self::Sequence(children) => children.iter().all(Self::done),
            _ => false,
        }
    }

    fn deadline(&self, now: Instant) -> Option<Instant> {
        match self {
            Self::Done => None,
            Self::Batch(children) => children.iter().filter_map(|job| job.deadline(now)).min(),
            Self::Sequence(children) => children.iter().find_map(|job| job.deadline(now)),
            Self::Scoped(scope, job) if !scope.cancelled() => job.deadline(now),
            Self::Scoped(..) => Some(now),
            Self::Timer(at, _) => Some(*at),
            Self::Waiting(..) => Some(now + WORKER_POLL),
            Self::Http(_, _, until) | Self::Request(_, _, Some(until)) => {
                Some((*until).min(now + WORKER_POLL))
            }
            _ => Some(now),
        }
    }

    fn prepare(&mut self, actions: &mut Actions, now: Instant, scope: Option<&Arc<Cancellation>>) {
        if workers::cancelled(scope) {
            *self = Self::Done;
            return;
        }
        match self {
            Self::Batch(children) => {
                for child in children.iter_mut() {
                    child.prepare(actions, now, scope);
                }
                children.retain(|job| !job.done());
                return;
            }
            Self::Sequence(children) => {
                while let Some(child) = children.front_mut() {
                    child.prepare(actions, now, scope);
                    if !child.done() {
                        break;
                    }
                    children.pop_front();
                }
                return;
            }
            Self::Scoped(scope, child) => {
                child.prepare(actions, now, Some(scope));
                return;
            }
            Self::Named(..)
            | Self::Cancel(_)
            | Self::Focus(_)
            | Self::Window(..)
            | Self::After(..)
            | Self::Post(..)
            | Self::Request(..) => (),
            _ => return,
        }
        *self = match std::mem::replace(self, Self::Done) {
            Self::Named(key, mut child) => {
                let scope = Cancellation::new(scope);
                actions.cancel(&key);
                actions.named.insert(key, Arc::downgrade(&scope));
                child.prepare(actions, now, Some(&scope));
                Self::Scoped(scope, child)
            }
            Self::Cancel(key) => {
                actions.cancel(&key);
                Self::Done
            }
            Self::Focus(id) => {
                actions.focus = Some(id);
                Self::Done
            }
            Self::Window(command, data) => {
                actions.window(command, data, scope);
                Self::Done
            }
            Self::After(duration, message) => Self::Timer(saturating_add(now, duration), message),
            Self::Post(task, then)
                if task
                    .permission()
                    .is_some_and(|p| !actions.permissions.allows(p)) =>
            {
                Self::Respond(Err(Error::PermissionDenied), then)
            }
            Self::Post(task, then) => match actions.workers.post(task, scope) {
                Ok(pending) => Self::Waiting(pending, then),
                Err(error) => Self::Respond(Err(error), then),
            },
            Self::Request(_, then, _) if !actions.permissions.allows("network") => {
                Self::Respond(Err(Error::PermissionDenied), then)
            }
            Self::Request(request, then, deadline) => {
                let until = deadline.unwrap_or_else(|| saturating_add(now, request.timeout));
                if now >= until {
                    Self::Respond(Err(Error::Timeout), then)
                } else if !actions.workers.network_available() {
                    Self::Request(request, then, Some(until))
                } else {
                    match actions.workers.http(request, until, scope) {
                        Ok(http) => Self::Http(http, then, until),
                        Err(error) => Self::Respond(Err(error), then),
                    }
                }
            }
            _ => unreachable!("only new jobs are started"),
        };
    }

    fn take(&mut self, now: Instant) -> Option<Delivery> {
        let result = match self {
            Self::Batch(children) => return children.iter_mut().find_map(|child| child.take(now)),
            Self::Sequence(children) => return children.front_mut()?.take(now),
            Self::Scoped(scope, child) if !scope.cancelled() => return child.take(now),
            Self::Waiting(pending, _) => Some(try_reply(&pending.rx)?),
            Self::Http(http, _, until) => Some(match try_reply(&http.rx) {
                Some(reply) => reply,
                None if now >= *until => Err(Error::Timeout),
                None => return None,
            }),
            Self::Timer(at, _) if now >= *at => None,
            Self::Send(_) | Self::Respond(..) => None,
            _ => return None,
        };
        match std::mem::replace(self, Self::Done) {
            Self::Send(message) | Self::Timer(_, message) => Some(Delivery::Message(message)),
            Self::Respond(result, then) => Some(Delivery::Response(then, result)),
            Self::Waiting(_, then) | Self::Http(_, then, _) => Some(Delivery::Response(
                then,
                result.expect("worker returned a result"),
            )),
            _ => unreachable!("only ready jobs deliver messages"),
        }
    }
}

impl Actions {
    fn window_error(&mut self, message: String, scope: Option<&Arc<Cancellation>>) {
        if self.window_errors.len() >= MAX_WINDOW_QUEUE {
            self.window_errors
                .retain(|error| !workers::cancelled(error.scope.as_ref()));
        }
        if self.window_errors.len() < MAX_WINDOW_QUEUE {
            self.window_errors.push_back(ScopedMessage {
                payload: message,
                scope: scope.cloned(),
            });
        }
    }

    fn window(&mut self, command: String, data: String, scope: Option<&Arc<Cancellation>>) {
        let permission = match command.as_str() {
            "menu.set" | "menu.clear" => Some("menu"),
            "tray.set" | "tray.clear" => Some("tray"),
            "shortcut.register" | "shortcut.unregister" => Some("global-shortcut"),
            "open" | "close" | "title" | "minimize" | "maximize" | "toggle_maximize"
            | "restore" | "fullscreen" | "focus" | "displays" => None,
            _ => {
                self.window_error("unknown window command".into(), scope);
                return;
            }
        };
        if let Some(permission) = permission.filter(|p| !self.permissions.allows(p)) {
            self.window_error(
                format!("window command requires the {permission} permission"),
                scope,
            );
            return;
        }
        if self.windows.len() >= MAX_WINDOW_QUEUE {
            self.windows
                .retain(|command| !workers::cancelled(command.scope.as_ref()));
        }
        if self.windows.len() >= MAX_WINDOW_QUEUE {
            self.window_error("too many pending window commands".into(), scope);
        } else {
            self.windows.push_back(WindowCommand {
                name: command,
                data,
                scope: scope.cloned(),
            });
        }
    }

    fn cancel(&mut self, key: &str) {
        if let Some(scope) = self.named.remove(key).and_then(|scope| scope.upgrade()) {
            scope.cancel();
        }
    }
}

fn try_reply(rx: &Receiver<Outcome<Reply>>) -> Option<Outcome<Reply>> {
    match rx.try_recv() {
        Ok(reply) => Some(reply),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err(workers::disconnected())),
    }
}

fn variant(value: &Value) -> Result<(u16, &[Value])> {
    match value {
        Value::Variant(value) => Ok((value.tag, &value.fields)),
        _ => bail!("expected a host SDK variant"),
    }
}

fn limited(value: &Value, limit: usize, error: Error, budget: &Budget) -> Outcome<String> {
    let text = value
        .text()
        .map_err(|_| Error::InvalidRequest("expected text".into()))?;
    if text.len() > limit {
        return Err(error);
    }
    budget.charge(text.len())?;
    Ok(text.to_owned())
}

fn platform_event_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

fn decode_request(value: &Value, budget: &Budget) -> Outcome<Request> {
    fn invalid() -> Error {
        Error::InvalidRequest("invalid HTTP request or request exceeds its size limit".into())
    }
    let (0, [method, url, headers, body, timeout]) = variant(value).map_err(|_| invalid())? else {
        return Err(invalid());
    };
    let headers = headers.list_iter().map_err(|_| invalid())?;
    if headers.len() > 64 {
        return Err(invalid());
    }
    let headers = headers
        .map(|header| {
            let (0, [name, value]) = variant(header).map_err(|_| invalid())? else {
                return Err(invalid());
            };
            Ok((
                limited(name, 128, invalid(), budget)?,
                limited(value, 8192, invalid(), budget)?,
            ))
        })
        .collect::<Outcome<_>>()?;
    let timeout = timeout.int().map_err(|_| invalid())?;
    if !(1..=120_000).contains(&timeout) {
        return Err(Error::InvalidRequest(
            "HTTP timeout must be 1 to 120000 ms".into(),
        ));
    }
    Ok(Request {
        method: limited(method, 32, invalid(), budget)?,
        url: limited(url, 8192, invalid(), budget)?,
        headers,
        body: limited(body, workers::MAX_HTTP_BODY, invalid(), budget)?,
        timeout: Duration::from_millis(timeout as u64),
    })
}

fn saturating_add(now: Instant, mut duration: Duration) -> Instant {
    loop {
        if let Some(at) = now.checked_add(duration) {
            return at;
        }
        duration /= 2;
    }
}

enum Delivery {
    Message(Value),
    Response(Value, Outcome<Reply>),
    Invoke(Value, Value),
}

impl Delivery {
    fn deliver(self, vm: &mut Vm) -> Result<Value> {
        match self {
            Self::Message(message) => Ok(message),
            Self::Invoke(then, data) => vm
                .apply(&then, &[&data])
                .context("running subscription callback"),
            Self::Response(then, result) => vm
                .apply(&then, &[&result_value(result)?])
                .context("running effect callback"),
        }
    }
}

fn result_value(result: Outcome<Reply>) -> Result<Value> {
    let reply = match result {
        Ok(Reply::Unit) => Value::variant(0, vec![])?,
        Ok(Reply::Text(text)) => Value::string(text),
        Ok(Reply::Count(count)) => Value::Int(count),
        Ok(Reply::Files(entries)) => Value::sequence(
            entries
                .into_iter()
                .map(|entry| {
                    Value::variant(
                        0,
                        vec![
                            Value::string(entry.name),
                            Value::Bool(entry.is_directory),
                            Value::Int(i64::try_from(entry.size).unwrap_or(i64::MAX)),
                        ],
                    )
                })
                .collect::<Result<_>>()?,
        )?,
        Ok(Reply::Rows(rows)) => sql_rows(rows)?,
        Ok(Reply::Page(page)) => Value::variant(
            0,
            vec![
                Value::sequence(page.columns.into_iter().map(Value::string).collect())?,
                sql_rows(page.rows)?,
                Value::Bool(page.has_more),
            ],
        )?,
        Ok(Reply::Http(reply)) => {
            let headers = reply
                .headers
                .into_iter()
                .map(|(name, value)| {
                    Value::variant(0, vec![Value::string(name), Value::string(value)])
                })
                .collect::<Result<_>>()?;
            Value::variant(
                0,
                vec![
                    Value::Int(i64::from(reply.status)),
                    Value::sequence(headers)?,
                    Value::string(reply.body),
                ],
            )?
        }
        Err(error) => {
            let (tag, detail) = match error {
                Error::NotFound => (0, None),
                Error::InvalidPath => (1, None),
                Error::PermissionDenied => (2, None),
                Error::Timeout => (3, None),
                Error::Network(message) => (4, Some(message)),
                Error::Io(message) => (5, Some(message)),
                Error::Clipboard(message) => (6, Some(message)),
                Error::InvalidRequest(message) => (7, Some(message)),
                Error::AlreadyExists => (8, None),
                Error::Database(message) => (9, Some(message)),
                Error::Platform(message) => (10, Some(message)),
            };
            let error = Value::variant(tag, detail.into_iter().map(Value::string).collect())?;
            return Value::variant(1, vec![error]);
        }
    };
    Value::variant(0, vec![reply])
}

fn sql_rows(rows: Vec<Vec<SqlValue>>) -> Result<Value> {
    Value::sequence(
        rows.into_iter()
            .map(|row| {
                Value::sequence(
                    row.into_iter()
                        .map(|cell| {
                            let (tag, value) = match cell {
                                SqlValue::Null => (0, None),
                                SqlValue::Integer(value) => (1, Some(Value::Int(value))),
                                SqlValue::Real(value) => (2, Some(Value::Float(value))),
                                SqlValue::Text(value) => (3, Some(Value::string(value))),
                                SqlValue::Blob(value) => {
                                    (4, Some(Value::string(STANDARD.encode(value))))
                                }
                            };
                            Value::variant(tag, value.into_iter().collect())
                        })
                        .collect::<Result<_>>()?,
                )
            })
            .collect::<Result<_>>()?,
    )
}
