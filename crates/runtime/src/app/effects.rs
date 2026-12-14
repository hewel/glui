use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use anyhow::{Result, bail, ensure};
use glui_vm::{Value, Vm};

mod database;
mod host;
mod http;
mod job;
mod markdown;
mod platform;
mod reply;
mod sidecar;
mod sse;
pub(crate) mod storage;
mod stream;
mod subscriptions;
#[cfg(test)]
mod tests;
mod transfer;
mod workers;

pub use host::HostRegistry;
use job::{Budget, Job};
pub(super) use reply::Delivery;
pub(in crate::app) use storage::Storage;
pub(super) use stream::StreamBudget;
use subscriptions::Subscriptions;
pub use workers::{Cancellation as HostCancellation, Error as HostError};
use workers::{Cancellation, Workers};

const WORKER_POLL: Duration = Duration::from_millis(16);
const MAX_DEPTH: usize = 64;
const MAX_EFFECTS: usize = 2048;
const MAX_WINDOW_QUEUE: usize = 64;
pub(super) const MAX_EVENT_DATA: usize = 64 * 1024;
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
    "host",
    "sidecar",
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

type ScopePath = Vec<Arc<str>>;

#[derive(Eq, Hash, PartialEq)]
struct TaskIdentity {
    path: ScopePath,
    // A scope owns all its concurrent branches; a name owns just one generation.
    key: Option<String>,
}

pub(super) struct Scroll {
    pub id: String,
    // None reveals the target rather than positioning its contents.
    pub offset: Option<(i64, i64)>,
}

struct Actions {
    workers: Workers,
    tasks: HashMap<TaskIdentity, Vec<Weak<Cancellation>>>,
    generation: u64,
    focus: Option<ScopedMessage<String>>,
    scrolls: Vec<ScopedMessage<Scroll>>,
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

    pub(super) fn hosts(&self) -> &HostRegistry {
        &self.actions.workers.hosts
    }

    pub(super) fn with_hosts(mut self, hosts: HostRegistry) -> Self {
        self.actions.workers.hosts = hosts;
        self
    }

    pub(super) fn replacement(&self, namespace: &str) -> Result<Self> {
        let current = &self.actions.workers;
        let mut replacement = if current.storage.namespace == namespace {
            Self::with_workers(current.fork())?
        } else {
            Self::new(namespace)?.with_hosts(current.hosts.clone())
        };
        replacement.actions.permissions = self.actions.permissions;
        replacement.actions.workers.wakeup = current.wakeup.clone();
        Ok(replacement)
    }

    pub(super) fn set_wakeup(&self, wake: impl Fn() + Send + Sync + 'static) {
        self.actions.workers.wakeup.install(wake);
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
                tasks: HashMap::new(),
                generation: 0,
                focus: None,
                scrolls: Vec::new(),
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
        if !self.actions.permissions.allows("network") {
            self.subscriptions.revoke_network();
        }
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
        let job = Job::decode(
            effect,
            0,
            &budget,
            self.actions.permissions,
            &mut Vec::new(),
        )?;
        let bytes = MAX_PENDING_BYTES - budget.bytes.get();
        if !self.has_room(bytes) {
            // Evaluate only commands that run before this update would wait.
            // Existing work stays intact until submit_prepared commits the update.
            let mut canceled_keys = Vec::new();
            if job.starts_pending(&mut canceled_keys, true) {
                let scopes: HashSet<_> = self
                    .actions
                    .tasks
                    .iter()
                    .filter(|(id, _)| canceled_keys.iter().any(|cancel| cancel.matches(id)))
                    .flat_map(|(_, tasks)| tasks.iter().filter_map(Weak::upgrade))
                    .map(|task| task.generation)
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
        self.subscriptions.start_watches(&mut self.actions.workers);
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

    fn enqueue(&mut self, Prepared(mut job, bytes): Prepared, now: Instant) {
        self.actions.tasks.retain(|_, tasks| {
            tasks.retain(|task| task.strong_count() != 0);
            !tasks.is_empty()
        });
        job.prepare(&mut self.actions, now, None);
        if !job.done() {
            if !self.has_room(bytes) {
                self.prune_finished();
            }
            self.pending_bytes += bytes;
            self.jobs.push_back(Prepared(job, bytes));
        }
    }

    pub(super) fn stage_subscriptions(&mut self, subscriptions: &Value) -> Result<()> {
        self.subscriptions.replace(
            subscriptions,
            None,
            Instant::now(),
            self.actions.permissions,
        )
    }

    pub(super) fn subscribe(&mut self, subscriptions: &Value) -> Result<()> {
        self.subscriptions.replace(
            subscriptions,
            Some(&mut self.actions.workers),
            Instant::now(),
            self.actions.permissions,
        )
    }

    // Resolve one deferred event against the current subscriptions. Keep its
    // fan-out in the normal delivery queue so each update can yield separately.
    pub(super) fn poll_deferred(
        &mut self,
        vm: &mut Vm,
        deferred: &mut VecDeque<(String, String)>,
        budget: &mut StreamBudget,
    ) -> Result<Option<Value>> {
        while self.messages.is_empty()
            && let Some((name, data)) = deferred.pop_front()
        {
            let messages = self.platform(&name, &data, vm)?;
            self.messages
                .extend(messages.into_iter().map(|payload| ScopedMessage {
                    payload,
                    scope: None,
                }));
        }
        self.poll_with_budget(vm, budget)
    }

    fn poll_with_budget(
        &mut self,
        vm: &mut Vm,
        budget: &mut StreamBudget,
    ) -> Result<Option<Value>> {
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
            && let Some(message) = self
                .subscriptions
                .poll(&mut self.actions.workers, now, budget)
        {
            self.prefer_subscription = false;
            return message.deliver(vm).map(Some);
        }
        if let Some(message) = self.poll_job(now, budget) {
            self.prefer_subscription = true;
            return message.deliver(vm).map(Some);
        }
        if !self.prefer_subscription
            && let Some(message) = self
                .subscriptions
                .poll(&mut self.actions.workers, now, budget)
        {
            return message.deliver(vm).map(Some);
        }
        Ok(None)
    }

    fn poll_job(&mut self, now: Instant, budget: &mut StreamBudget) -> Option<Delivery> {
        for _ in 0..self.jobs.len() {
            let Prepared(mut job, bytes) = self.jobs.pop_front().expect("known queue length");
            job.prepare(&mut self.actions, now, None);
            let result = job.take(now, budget);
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

    pub(super) fn has_frame(&self) -> bool {
        self.subscriptions.has_frame()
    }

    pub(super) fn frame(&self, vm: &mut Vm, elapsed: Duration) -> Result<Vec<Value>> {
        self.subscriptions.frame(vm, elapsed)
    }

    pub(super) fn event(&mut self, vm: &mut Vm, name: &str, data: &str) -> Result<Vec<Value>> {
        self.subscriptions.event(vm, name, data)
    }

    pub(super) fn platform(&self, name: &str, data: &str, vm: &mut Vm) -> Result<Vec<Value>> {
        ensure!(
            (platform_event_name(name) || name == "window.message") && data.len() <= MAX_EVENT_DATA,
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
        self.actions
            .focus
            .take()
            .filter(|focus| !workers::cancelled(focus.scope.as_ref()))
            .map(|focus| focus.payload)
    }

    pub(super) fn has_scrolls(&self) -> bool {
        !self.actions.scrolls.is_empty()
    }

    pub(super) fn drain_scrolls(&mut self, mut apply: impl FnMut(&Scroll)) {
        let queue = &mut self.actions.scrolls;
        // Cancel before coalescing: a cancelled replacement cannot hide a
        // still-live request. Keep each winner at its original batch position.
        queue.retain(|request| !workers::cancelled(request.scope.as_ref()));
        let mut last = HashMap::new();
        if queue.len() > 1 {
            for (index, request) in queue.iter().enumerate() {
                if request.payload.offset.is_some() {
                    last.insert(&request.payload.id, index);
                }
            }
        }
        for (index, request) in queue.iter().enumerate() {
            let scroll = &request.payload;
            if scroll.offset.is_none() || last.get(&scroll.id).is_none_or(|&i| i == index) {
                apply(scroll);
            }
        }
        queue.clear();
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        let now = Instant::now();
        self.jobs
            .iter()
            .filter_map(|Prepared(job, _)| job.deadline(now))
            .chain(self.subscriptions.deadline(now))
            .chain(
                self.subscriptions
                    .headless_deadline(&self.actions.workers, now),
            )
            .chain(self.actions.focus.as_ref().map(|_| now))
            .chain(self.has_scrolls().then_some(now))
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
            && !self.has_scrolls()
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
        for scope in self
            .actions
            .tasks
            .values()
            .flatten()
            .filter_map(Weak::upgrade)
        {
            scope.cancel();
        }
    }
}

impl TaskIdentity {
    fn matches(&self, other: &Self) -> bool {
        if self.key.is_some() {
            self == other
        } else {
            other.path.starts_with(&self.path)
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
            "open" | "send" | "close" | "title" | "minimize" | "maximize" | "toggle_maximize"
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

    fn start(&mut self, id: TaskIdentity, parent: Option<&Arc<Cancellation>>) -> Arc<Cancellation> {
        if id.key.is_some() {
            self.cancel(&id);
        }
        self.generation += 1;
        let task = Cancellation::owned(parent, self.generation);
        self.tasks
            .entry(id)
            .or_default()
            .push(Arc::downgrade(&task));
        task
    }

    fn cancel(&mut self, id: &TaskIdentity) {
        self.generation += 1;
        let invalidate = |tasks: &[Weak<Cancellation>]| {
            for task in tasks.iter().filter_map(Weak::upgrade) {
                task.cancel();
            }
        };
        if id.key.is_some() {
            if let Some(tasks) = self.tasks.remove(id) {
                invalidate(&tasks);
            }
        } else {
            self.tasks.retain(|other, tasks| {
                if !id.matches(other) {
                    return true;
                }
                invalidate(tasks);
                false
            });
        }
    }
}

fn variant(value: &Value) -> Result<(u16, &[Value])> {
    match value {
        Value::Variant(value) => Ok((value.tag, &value.fields)),
        _ => bail!("expected a host SDK variant"),
    }
}

fn platform_event_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}

fn saturating_add(now: Instant, mut duration: Duration) -> Instant {
    loop {
        if let Some(at) = now.checked_add(duration) {
            return at;
        }
        duration /= 2;
    }
}
