use crate::time::{Duration, Instant};
use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Weak};

use anyhow::{Result, bail, ensure};
use glui_vm::{Value, Vm};

pub mod backend;
mod host;
mod mailbox;
pub use host::{EndpointLimits, EndpointSpec, ExecutionPolicy, PayloadKind};
pub use mailbox::{
    DeliveryPolicy, HostEvent, HostSender, HostStream, MailboxBudget, MailboxLimits, StreamLease,
};
mod job;
mod markdown;
mod reply;
pub mod subscriptions;
pub use backend::StreamBudget;
use backend::{Cancellation, EffectBackend};
pub use backend::{Cancellation as HostCancellation, EffectError as HostError};
use job::Budget;
pub use job::Job;
pub use reply::Delivery;
pub use subscriptions::PreparedSubscriptions;
pub use subscriptions::Subscriptions;

pub const WORKER_POLL: Duration = Duration::from_millis(16);
const MAX_DEPTH: usize = 64;
pub const MAX_EFFECTS: usize = 2048;
const MAX_WINDOW_QUEUE: usize = 64;
pub const MAX_EVENT_DATA: usize = 64 * 1024;
pub const MAX_TEXT: usize = 16 * 1024 * 1024;
const MAX_PENDING_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowMessage {
    pub sender: String,
    pub channel: String,
    pub payload: String,
}

impl WindowMessage {
    pub(super) fn validate(&self) -> Result<()> {
        use super::input::valid_key;
        ensure!(
            valid_key(&self.sender) && valid_key(&self.channel),
            "invalid window ID or channel"
        );
        ensure!(
            self.payload.len() <= MAX_EVENT_DATA,
            "window message exceeds the size limit"
        );
        Ok(())
    }
}

pub enum DeferredEvent {
    Platform(String, String),
    WindowMessage(WindowMessage),
}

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
pub struct Permissions(u16);

impl Permissions {
    pub const LEGACY: Self = Self(0b111);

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

pub struct Prepared(pub Job, pub usize);

pub struct Effects<B> {
    pub(super) surfaces: super::surfaces::SurfaceRegistry,
    pub jobs: VecDeque<Prepared>,
    pub pending_bytes: usize,
    pub actions: Actions<B>,
    pub subscriptions: Subscriptions,
    prefer_subscription: bool,
    messages: VecDeque<ScopedMessage<Value>>,
}

/// Keep both notifications in one queue slot with the same cancellation scope.
#[derive(Debug)]
pub struct WindowFailure {
    message: String,
    shortcut: Option<String>,
}

impl WindowFailure {
    pub fn command(command: &str, data: &str, code: &str, message: String) -> Self {
        if command != "shortcut.register" {
            return Self {
                message,
                shortcut: None,
            };
        }
        // Recover the ID even if another field failed strict command decoding.
        #[derive(serde::Deserialize)]
        struct Target {
            id: String,
        }
        let target = serde_json::from_str::<Target>(data).ok();
        Self::shortcut(target.as_ref().map_or("", |t| &t.id), code, message)
    }

    pub fn shortcut(id: &str, code: &str, mut message: String) -> Self {
        // Invalid commands and portal diagnostics can contain arbitrary text.
        // Leave room for JSON escapes (up to six bytes per input byte).
        let id = if id.len() <= 256 { id } else { "" };
        message.truncate(message.floor_char_boundary(MAX_EVENT_DATA / 8));
        let shortcut = serde_json::json!({
            "operation": "shortcut.register", "id": id, "code": code, "message": message
        })
        .to_string();
        if !id.is_empty() {
            message = format!("shortcut.register ({id}): {message}");
        }
        Self {
            message,
            shortcut: Some(shortcut),
        }
    }

    pub fn events(&self) -> impl Iterator<Item = (&'static str, &str)> {
        self.shortcut
            .as_deref()
            .map(|data| ("shortcut_error", data))
            .into_iter()
            .chain([("window_error", self.message.as_str())])
    }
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
pub struct TaskIdentity {
    path: ScopePath,
    // A scope owns all its concurrent branches; a name owns just one generation.
    key: Option<String>,
}

pub struct Scroll {
    pub id: String,
    // None reveals the target rather than positioning its contents.
    pub offset: Option<(i64, i64)>,
}

pub struct Actions<B> {
    pub backend: B,
    tasks: HashMap<TaskIdentity, Vec<Weak<Cancellation>>>,
    generation: u64,
    focus: Option<ScopedMessage<String>>,
    scrolls: Vec<ScopedMessage<Scroll>>,
    windows: VecDeque<WindowCommand>,
    window_errors: VecDeque<ScopedMessage<WindowFailure>>,
    permissions: Permissions,
    hosts: host::HostAccess,
}

impl<B: super::AppBackend> Effects<B> {
    pub fn replacement(&self, namespace: &str) -> Result<Self> {
        let mut next = Self::with_backend(self.backend().replacement(namespace)?);
        next.actions.permissions = self.actions.permissions;
        next.actions.hosts = self.actions.hosts.clone();
        Ok(next)
    }
}
impl<B: EffectBackend> Effects<B> {
    pub fn backend(&self) -> &B {
        &self.actions.backend
    }
    pub fn set_wakeup(&self, wake: impl Fn() + Send + Sync + 'static) {
        self.actions.backend.wakeup().install(wake);
    }

    pub fn inherit_lifecycle(&mut self, previous: &Self) {
        self.subscriptions.background = previous.subscriptions.background;
    }

    pub fn with_backend(backend: B) -> Self {
        Self {
            surfaces: Default::default(),
            jobs: VecDeque::new(),
            pending_bytes: 0,
            actions: Actions {
                backend,
                tasks: HashMap::new(),
                generation: 0,
                focus: None,
                scrolls: Vec::new(),
                windows: VecDeque::new(),
                window_errors: VecDeque::new(),
                permissions: Permissions::LEGACY,
                hosts: Default::default(),
            },
            subscriptions: Subscriptions::default(),
            prefer_subscription: false,
            messages: VecDeque::new(),
        }
    }

    /// Set the app's capability manifest before running init or subscriptions.
    pub fn set_permissions(&mut self, permissions: &[String]) {
        self.actions.permissions = Permissions(
            permissions
                .iter()
                .fold(0, |bits, name| bits | Permissions::bit(name)),
        );
        self.actions.hosts.set_package(permissions);
        self.enforce_hosts();
        if !self.actions.permissions.allows("network") {
            self.subscriptions.revoke_network();
        }
        if !self.actions.permissions.allows("filesystem") {
            self.subscriptions.drop_files();
        }
    }

    /// Intersect the package grants with an optional embedding allowlist.
    pub fn set_host_policy(&mut self, namespaces: Option<HashSet<String>>) {
        self.actions.hosts.set_policy(namespaces);
        self.enforce_hosts();
    }

    pub(super) fn allows_surface(&self, kind: &str) -> bool {
        self.actions.hosts.allows(kind)
    }

    pub fn revoke_host(&mut self, namespace: &str) {
        self.actions.hosts.revoke(namespace);
        self.enforce_hosts();
    }

    fn enforce_hosts(&mut self) {
        self.surfaces
            .retain_allowed(|kind| self.actions.hosts.allows(kind));
        for Prepared(job, _) in &mut self.jobs {
            job.revoke(&self.actions.hosts);
        }
        self.prune_finished();
        self.subscriptions.revoke_hosts(&self.actions.hosts);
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

    pub fn prepare(&self, effect: &Value) -> Result<Prepared> {
        let budget = Budget {
            nodes: Cell::new(MAX_EFFECTS),
            bytes: Cell::new(MAX_PENDING_BYTES),
        };
        let job = Job::decode(effect, 0, &budget, &self.actions, &mut Vec::new())?;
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

    pub fn submit_prepared(&mut self, prepared: Prepared) {
        self.prune_finished();
        self.enqueue(prepared, Instant::now());
    }

    /// Publish staged startup work only after its aggregate admission succeeds.
    pub fn submit_startup(&mut self, staged: Vec<Prepared>) -> Result<()> {
        self.preflight_startup(&staged)?;
        self.start(staged);
        Ok(())
    }

    pub(super) fn preflight_startup(&self, staged: &[Prepared]) -> Result<()> {
        ensure!(
            self.jobs.is_empty(),
            "startup effects must precede pending work"
        );
        Self::validate_startup(staged.iter())
    }

    pub(super) fn start(&mut self, staged: Vec<Prepared>) {
        self.subscriptions.start_watches(&mut self.actions.backend);
        for prepared in staged {
            self.enqueue(prepared, Instant::now());
        }
    }

    /// Bound staged startup work without publishing any of its effects.
    pub fn validate_startup<'a>(staged: impl Iterator<Item = &'a Prepared>) -> Result<()> {
        let mut remaining = MAX_PENDING_BYTES;
        for (index, Prepared(_, bytes)) in staged.enumerate() {
            ensure!(
                index < MAX_EFFECTS && *bytes <= remaining,
                "startup effects exceed the queue budget"
            );
            remaining -= bytes;
        }
        Ok(())
    }

    pub fn enqueue(&mut self, Prepared(mut job, bytes): Prepared, now: Instant) {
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

    pub fn prepare_subscriptions(&self, value: &Value) -> Result<PreparedSubscriptions> {
        Subscriptions::prepare_subscriptions(value, Instant::now(), self.actions.permissions)
    }

    pub fn commit_subscriptions(&mut self, mut prepared: PreparedSubscriptions, startup: bool) {
        prepared.authorize(&self.actions.hosts);
        self.subscriptions
            .commit_subscriptions(prepared, (!startup).then_some(&mut self.actions.backend));
    }

    // Resolve one deferred event against the current subscriptions. Keep its
    // fan-out in the normal delivery queue so each update can yield separately.
    pub fn poll_deferred(
        &mut self,
        vm: &mut Vm,
        deferred: &mut VecDeque<DeferredEvent>,
        budget: &mut StreamBudget,
        now: Instant,
    ) -> Result<Option<Value>> {
        while self.messages.is_empty()
            && let Some(event) = deferred.pop_front()
        {
            let messages = match event {
                DeferredEvent::Platform(name, data) => self.platform(&name, &data, vm)?,
                DeferredEvent::WindowMessage(message) => self.window_message(&message, vm)?,
            };
            self.messages
                .extend(messages.into_iter().map(|payload| ScopedMessage {
                    payload,
                    scope: None,
                }));
        }
        self.poll_with_budget(vm, budget, now)
    }

    pub fn poll_with_budget(
        &mut self,
        vm: &mut Vm,
        budget: &mut StreamBudget,
        now: Instant,
    ) -> Result<Option<Value>> {
        loop {
            while let Some(message) = self.messages.pop_front() {
                if !backend::cancelled(message.scope.as_ref()) {
                    return Ok(Some(message.payload));
                }
            }
            let Some(error) = self.actions.window_errors.pop_front() else {
                break;
            };
            if !backend::cancelled(error.scope.as_ref()) {
                for (name, data) in error.payload.events() {
                    let messages = self.platform(name, data, vm)?;
                    self.messages
                        .extend(messages.into_iter().map(|payload| ScopedMessage {
                            payload,
                            scope: error.scope.clone(),
                        }));
                }
            }
        }
        if self.prefer_subscription
            && let Some(message) = self
                .subscriptions
                .poll(&mut self.actions.backend, now, budget)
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
                .poll(&mut self.actions.backend, now, budget)
        {
            return message.deliver(vm).map(Some);
        }
        Ok(None)
    }

    pub fn poll_job(&mut self, now: Instant, budget: &mut StreamBudget) -> Option<Delivery> {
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

    pub fn has_frame(&self) -> bool {
        self.subscriptions.has_frame()
    }

    pub fn frame(&self, vm: &mut Vm, elapsed: Duration) -> Result<Vec<Value>> {
        self.subscriptions.frame(vm, elapsed)
    }

    pub fn event(&mut self, vm: &mut Vm, name: &str, data: &str) -> Result<Vec<Value>> {
        self.subscriptions.event(vm, name, data)
    }

    pub fn window_message(&self, message: &WindowMessage, vm: &mut Vm) -> Result<Vec<Value>> {
        message.validate()?;
        self.subscriptions.window_message(vm, message)
    }

    pub fn platform(&self, name: &str, data: &str, vm: &mut Vm) -> Result<Vec<Value>> {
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

    pub fn take_window(&mut self) -> Option<(String, String)> {
        while let Some(command) = self.actions.windows.pop_front() {
            if !backend::cancelled(command.scope.as_ref()) {
                return Some((command.name, command.data));
            }
        }
        None
    }

    pub fn take_focus(&mut self) -> Option<String> {
        self.actions
            .focus
            .take()
            .filter(|focus| !backend::cancelled(focus.scope.as_ref()))
            .map(|focus| focus.payload)
    }

    pub fn has_scrolls(&self) -> bool {
        !self.actions.scrolls.is_empty()
    }

    pub fn drain_scrolls(&mut self, mut apply: impl FnMut(&Scroll)) {
        let queue = &mut self.actions.scrolls;
        // Cancel before coalescing: a cancelled replacement cannot hide a
        // still-live request. Keep each winner at its original batch position.
        queue.retain(|request| !backend::cancelled(request.scope.as_ref()));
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

    pub fn deadline(&self) -> Option<Instant> {
        let now = Instant::now();
        self.jobs
            .iter()
            .filter_map(|Prepared(job, _)| job.deadline(now))
            .chain(self.subscriptions.deadline(now))
            .chain(
                self.subscriptions
                    .headless_deadline(&self.actions.backend, now),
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

    pub fn is_idle(&self) -> bool {
        self.actions.focus.is_none()
            && !self.has_scrolls()
            && self.actions.windows.is_empty()
            && self.actions.window_errors.is_empty()
            && self.messages.is_empty()
            && self.jobs.iter().all(|Prepared(job, _)| job.done())
            && !self.pending_io()
    }

    pub fn pending_io(&self) -> bool {
        self.actions.backend.pending_io()
    }
}

impl<B> Drop for Effects<B> {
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

impl<B> Actions<B> {
    fn window_error(&mut self, failure: WindowFailure, scope: Option<&Arc<Cancellation>>) {
        if self.window_errors.len() >= MAX_WINDOW_QUEUE {
            self.window_errors
                .retain(|error| !backend::cancelled(error.scope.as_ref()));
        }
        if self.window_errors.len() < MAX_WINDOW_QUEUE {
            self.window_errors.push_back(ScopedMessage {
                payload: failure,
                scope: scope.cloned(),
            });
        }
    }

    fn window(&mut self, command: String, data: String, scope: Option<&Arc<Cancellation>>) {
        let failure = |code: &str, message| WindowFailure::command(&command, &data, code, message);
        let permission = match command.as_str() {
            "menu.set" | "menu.clear" => Some("menu"),
            "tray.set" | "tray.clear" => Some("tray"),
            "shortcut.register" | "shortcut.unregister" => Some("global-shortcut"),
            "open" | "send" | "close" | "title" | "minimize" | "maximize" | "toggle_maximize"
            | "restore" | "fullscreen" | "focus" | "displays" => None,
            _ => {
                self.window_error(
                    failure("invalid_request", "unknown window command".into()),
                    scope,
                );
                return;
            }
        };
        if let Some(permission) = permission.filter(|p| !self.permissions.allows(p)) {
            self.window_error(
                failure(
                    "permission_denied",
                    format!("window command requires the {permission} permission"),
                ),
                scope,
            );
            return;
        }
        if self.windows.len() >= MAX_WINDOW_QUEUE {
            self.windows
                .retain(|command| !backend::cancelled(command.scope.as_ref()));
        }
        if self.windows.len() >= MAX_WINDOW_QUEUE {
            self.window_error(
                failure("unavailable", "too many pending window commands".into()),
                scope,
            );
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

pub fn variant(value: &Value) -> Result<(u16, &[Value])> {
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

#[test]
fn denied_shortcut_reaches_both_subscriptions_without_a_grant() -> Result<()> {
    use super::{App, input::editor_package};
    use glui_bytecode::Op;

    let contract: HashMap<String, String> = serde_json::from_str(include_str!(
        "../../../../packages/glui/test/desktop_contract.json"
    ))?;
    for event in ["shortcut_error", "window_error"] {
        let mut package = editor_package();
        let functions = &mut package.program.functions;
        functions[0].code[0] = Op::Text(0, contract["shortcut.register"].clone());
        functions[0].code[1] = Op::Text(1, "shortcut.register".into());
        functions[2].code[0] = Op::Text(1, event.into());
        let effects = Effects::with_backend(crate::session::Portable::default());
        let mut app = App::new(package, None, 1, effects, "main", None)?;
        app.tick_until(Instant::now())?;
        assert!(app.effects.take_window().is_none());
        let message = app.model.text()?;
        if event == "shortcut_error" {
            assert_eq!(message, contract[event]);
            app.enable_tools();
            app.platform(event, "live")?;
            app.rewind(1)?;
            app.platform(event, "deferred")?;
            app.resume_live()?;
            assert_eq!(app.model.text()?, "live");
            app.tick_until(Instant::now())?;
            assert_eq!(app.model.text()?, "deferred");
        } else {
            assert!(message.contains("show") && message.contains("global-shortcut"));
        }
    }
    Ok(())
}

fn saturating_add(now: Instant, mut duration: Duration) -> Instant {
    loop {
        if let Some(at) = now.checked_add(duration) {
            return at;
        }
        duration /= 2;
    }
}
