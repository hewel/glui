use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    hash::{BuildHasherDefault, Hasher},
    path::Path,
    rc::Rc,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use glui_bytecode::{
    Content, FragmentShape, Kind, Package, Program, SlotInput, SlotKind, Template,
};
use glui_vm::{ExecutionPlan, Step, Value, Vm};

mod access;
mod budget;
mod canvas;
#[cfg(test)]
mod children;
mod compose;
#[cfg(test)]
mod derived;
pub(crate) mod effects;
mod events;
mod fragment;
mod inspector;
mod matcher;
mod paint;
mod profile;
mod renderer;
mod scope;
mod smoke;
mod style;
#[cfg(test)]
#[path = "../../test_seed.rs"]
mod test_seed;
mod tools;
mod trace;
#[cfg(test)]
mod transaction;
mod window;

fn verify_runtime_support(template: &Template, program: &Program) -> Result<()> {
    ensure!(
        template.subs.len() == 1
            && template.subs[0].params == 0
            && program.slots.iter().all(|slot| slot.owner == 0
                && slot
                    .inputs
                    .iter()
                    .all(|input| matches!(input, SlotInput::Derived(_)))),
        "unsupported scoped UI template"
    );
    for (index, site) in template.subs[0].sites.iter().enumerate() {
        match &site.content {
            Content::Element {
                kind, click, input, ..
            } => compose::element_slots(
                *kind,
                site.parent.is_some(),
                click.is_some(),
                input.is_some(),
                index,
            )?,
            Content::Fragment { .. } => {
                ensure!(site.modifiers.is_empty(), "unsupported fragment modifiers")
            }
            Content::Branch { .. } | Content::Keyed { .. } => {
                anyhow::bail!("unsupported scoped UI template")
            }
        }
    }
    Ok(())
}

fn root_slot(step: &Step) -> usize {
    match *step {
        Step::Evaluate(slot) => slot,
        Step::Select { .. } | Step::DeferRows { .. } => unreachable!("unsupported scoped UI"),
    }
}

fn root_input(input: &SlotInput) -> usize {
    match *input {
        SlotInput::Derived(slot) => slot,
        SlotInput::Param { .. } => unreachable!("unsupported scoped UI"),
    }
}

use access::preferences::SystemPreferences;
use effects::Effects;
use events::Attributes;
use fragment::Fragment;
use matcher::Identity;
use profile::{FrameProfile, Stage};
use scope::{CompiledScope, ScopeState, SiteRef};
use style::Style;
use trace::{Observer, SlotTrace};
type NodeId = u64;

// Non-cryptographic: internal keys and bounded caches with exact hit checks.
type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<IdHasher>>;

#[derive(Default)]
struct IdHasher(u64);

impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    #[inline]
    fn write_u64(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }

    #[inline]
    fn write_u8(&mut self, word: u8) {
        self.write_u64(u64::from(word));
    }

    #[inline]
    fn write_u16(&mut self, word: u16) {
        self.write_u64(u64::from(word));
    }

    #[inline]
    fn write_u32(&mut self, word: u32) {
        self.write_u64(u64::from(word));
    }

    #[inline]
    fn write_usize(&mut self, word: usize) {
        self.write_u64(word as u64);
    }

    #[inline]
    fn write_i32(&mut self, word: i32) {
        self.write_u32(word as u32);
    }

    #[inline]
    fn write_i64(&mut self, word: i64) {
        self.write_u64(word as u64);
    }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut chunks = bytes.chunks_exact(8);
        for chunk in &mut chunks {
            self.write_u64(u64::from_ne_bytes(chunk.try_into().unwrap()));
        }
        let tail = chunks.remainder();
        if !tail.is_empty() {
            let mut word = [0; 8];
            word[..tail.len()].copy_from_slice(tail);
            self.write_u64(u64::from_ne_bytes(word));
        }
    }
}

const MAX_NODES: usize = 32_768;
const REUSE_WORK: usize = 64 * 1024;
const MAX_DERIVED_BYTES: usize = 32 << 20;
const MAX_DERIVED_VISITS: usize = 4 << 20;
const TURN_BUDGET: Duration = Duration::from_millis(8);

#[derive(Default)]
struct Scene {
    bytes: usize,
    nodes: Vec<Node>,
    index: FastMap<NodeId, usize>,
    scopes: Vec<Option<ScopeState>>,
    modifiers: HashMap<SiteRef, Vec<Value>>,
    derived: Vec<Option<Value>>,
    modal: Option<usize>,
    has_anchors: bool,
}

struct Node {
    id: NodeId,
    identity: Identity,
    parent: Option<usize>,
    kind: Kind,
    style: Style,
    text: String,
    placeholder: String,
    click: Option<Value>,
    input: Option<Value>,
    render: Option<fragment::Row>,
    attrs: Attributes,
}

impl Node {
    fn selectable(&self) -> bool {
        self.kind == Kind::Text && self.attrs.selectable
    }

    fn supports_selection(&self) -> bool {
        self.input.is_some() || self.selectable()
    }

    fn control_role(&self) -> bool {
        matches!(
            self.attrs.role.as_str(),
            "button" | "link" | "tab" | "menuitem" | "option" | "checkbox" | "radio" | "switch"
        )
    }

    fn pointer_control(&self) -> bool {
        self.kind == Kind::Button
            || self.control_role()
            || matches!(self.attrs.role.as_str(), "combobox" | "slider")
    }

    fn press_overlay(&self) -> bool {
        self.kind != Kind::Input
            && !matches!(
                self.attrs.role.as_str(),
                "link" | "checkbox" | "radio" | "switch" | "slider"
            )
            && (self.click.is_some()
                || (self.pointer_control()
                    && self
                        .attrs
                        .handlers
                        .iter()
                        .any(|handler| matches!(handler.name.as_str(), "click" | "pointer_down"))))
    }
}

impl Scene {
    fn node(&self, id: NodeId) -> Option<&Node> {
        self.index.get(&id).map(|&i| &self.nodes[i])
    }

    fn reindex(&mut self) {
        self.index.clear();
        self.index.reserve(self.nodes.len());
        self.modal = None;
        self.has_anchors = false;
        for (index, node) in self.nodes.iter().enumerate() {
            self.index.insert(node.id, index);
            self.has_anchors |= node.attrs.anchor.is_some();
            if node.attrs.modal {
                self.modal = Some(index);
            }
        }
    }
}

#[derive(Default)]
struct Dependencies {
    fields: BTreeMap<u16, Vec<usize>>,
    whole: Vec<usize>,
    volatile: Vec<usize>,
    dirty: Vec<usize>,
    consumers: Vec<Vec<usize>>,
    dirty_mask: Vec<bool>,
    pending_slots: std::ops::Range<usize>,
    candidates: Vec<Option<Value>>,
    derived_slots: Vec<usize>,
    #[cfg(test)]
    derived_limit: Option<usize>,
}

impl Dependencies {
    fn new(program: &Program) -> Self {
        let mut deps = Self::default();
        for (index, slot) in program.slots.iter().enumerate() {
            if slot.kind == SlotKind::Derived {
                deps.derived_slots.push(index);
            }
            if let Some(fields) = &slot.reads {
                for &field in fields {
                    deps.fields.entry(field).or_default().push(index);
                }
            } else {
                deps.whole.push(index);
            }
        }
        if !deps.derived_slots.is_empty() {
            let len = program.slots.len();
            deps.consumers.resize_with(len, Vec::new);
            deps.dirty_mask.resize(len, false);
            deps.candidates.resize(len, None);
            deps.dirty.reserve(len);
            for (index, slot) in program.slots.iter().enumerate() {
                for input in &slot.inputs {
                    if let SlotInput::Derived(dep) = *input {
                        deps.consumers[dep].push(index);
                    }
                }
            }
        }
        deps
    }

    fn derived<'a>(&'a self, scene: &'a Scene, slot: usize) -> &'a Value {
        self.candidates[slot]
            .as_ref()
            .or(scene.derived[slot].as_ref())
            .expect("verified derived input")
    }

    fn check_retained(&self, scene: &Scene) -> Result<()> {
        let limit = MAX_DERIVED_BYTES;
        #[cfg(test)]
        let limit = self.derived_limit.unwrap_or(limit);
        let values = self
            .derived_slots
            .iter()
            .filter_map(|&i| self.candidates[i].as_ref().or(scene.derived[i].as_ref()))
            .chain(
                scene
                    .scopes
                    .iter()
                    .flatten()
                    .flat_map(|scope| &scope.params),
            );
        Value::retained_bytes_many(values, limit, MAX_DERIVED_VISITS)
            .context("derived retained memory or traversal limit exceeded")?;
        Ok(())
    }

    fn enqueue(mask: &mut [bool], pending: &mut std::ops::Range<usize>, users: &[usize]) {
        // Both subscription lists and consumer lists are built in slot order.
        if let Some(&first) = users.first() {
            pending.start = pending.start.min(first);
            pending.end = pending.end.max(users[users.len() - 1] + 1);
            for &slot in users {
                mask[slot] = true;
            }
        }
    }

    // Once observed, keep this subscription even across failed turns. An
    // unnecessary evaluation is safe; losing the last committed draw is not.
    fn observe_random(&mut self, slot: usize) {
        if let Err(index) = self.volatile.binary_search(&slot) {
            self.volatile.insert(index, slot);
        }
    }

    fn next_dirty(&mut self, block: &[Step]) -> Option<usize> {
        // Runtime support currently guarantees one root step per slot, so
        // sparse schedules can seek directly to the next pending step.
        if self.dirty_mask.is_empty() {
            return self
                .pending_slots
                .next()
                .map(|i| root_slot(&block[self.dirty[i]]));
        }
        let slot = self.pending_slots.by_ref().find_map(|i| {
            let slot = root_slot(&block[i]);
            std::mem::take(&mut self.dirty_mask[slot]).then_some(slot)
        })?;
        self.dirty.push(slot);
        Some(slot)
    }

    fn schedule(
        &mut self,
        vm: &mut Vm,
        previous: &Value,
        next: &Value,
        observer: &mut impl Observer,
    ) -> Result<()> {
        self.dirty.clear();
        self.pending_slots = self.dirty_mask.len()..0;
        let mut seed = |users: &[usize]| {
            if self.dirty_mask.is_empty() {
                self.dirty.extend_from_slice(users);
            } else {
                Self::enqueue(&mut self.dirty_mask, &mut self.pending_slots, users);
            }
        };
        seed(&self.volatile);
        if !self.whole.is_empty() {
            let same = vm.same_bounded(previous, next, REUSE_WORK);
            if let Some(turn) = observer.turn() {
                turn.whole_model_changed = same != Some(true);
                turn.whole_model_conservative = same.is_none();
            }
            if same == Some(true) {
                if self.dirty_mask.is_empty() {
                    self.pending_slots = 0..self.dirty.len();
                }
                return Ok(());
            }
            seed(&self.whole);
        }
        for (&field, users) in &self.fields {
            let same = vm.same_bounded(previous.field(field)?, next.field(field)?, REUSE_WORK);
            if same != Some(true) {
                if let Some(turn) = observer.turn() {
                    turn.changed_fields.push(field);
                    if same.is_none() {
                        turn.conservative_fields.push(field);
                    }
                }
                seed(users);
            }
        }
        if self.dirty_mask.is_empty() {
            self.dirty.sort_unstable();
            self.dirty.dedup();
            self.pending_slots = 0..self.dirty.len();
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Target {
    Derived,
    Label(SiteRef),
    Click(SiteRef),
    Input(SiteRef),
    // Dense dynamic modifier index; static attributes consume no storage.
    Modifier { site: SiteRef, index: usize },
    Fragment(SiteRef, FragmentShape),
}

impl Target {
    fn compile(template: &Template, program: &Program) -> Vec<Self> {
        use glui_bytecode::{AttrSource, HandlerSource, Modifier, StyleSource};
        // The verifier guarantees exactly one binding for every non-derived slot.
        let mut targets = vec![Self::Derived; program.slots.len()];
        for (sub, scope) in template.subs.iter().enumerate() {
            for (i, spec) in scope.sites.iter().enumerate() {
                let site = SiteRef { sub, site: i };
                match spec.content {
                    Content::Element {
                        binding,
                        click,
                        input,
                        ..
                    } => {
                        if let Some(slot) = binding {
                            targets[slot] = Self::Label(site);
                        }
                        if let Some(slot) = click {
                            targets[slot] = Self::Click(site);
                        }
                        if let Some(slot) = input {
                            targets[slot] = Self::Input(site);
                        }
                    }
                    Content::Fragment { slot, shape } => {
                        targets[slot] = Self::Fragment(site, shape)
                    }
                    Content::Branch { .. } | Content::Keyed { .. } => {
                        unreachable!("unsupported scoped UI")
                    }
                }
                let mut index = 0;
                for modifier in &spec.modifiers {
                    let slot = match *modifier {
                        Modifier::Attr(AttrSource::Static { .. })
                        | Modifier::Style(StyleSource::Static(_)) => continue,
                        Modifier::Attr(
                            AttrSource::Fixed { value, .. } | AttrSource::Dynamic(value),
                        )
                        | Modifier::Handler(
                            HandlerSource::Fixed {
                                callback: value, ..
                            }
                            | HandlerSource::Dynamic(value),
                        )
                        | Modifier::Style(StyleSource::Dynamic(value)) => value,
                    };
                    targets[slot] = Self::Modifier { site, index };
                    index += 1;
                }
            }
        }
        targets
    }

    fn structural(self) -> bool {
        matches!(self, Self::Fragment(..))
    }

    fn site(self) -> SiteRef {
        match self {
            Self::Derived => unreachable!("derived slots have no UI site"),
            Self::Label(site)
            | Self::Click(site)
            | Self::Input(site)
            | Self::Modifier { site, .. }
            | Self::Fragment(site, _) => site,
        }
    }
}

enum Mount {
    Startup(Option<Value>),
    Replay,
}

struct ScenePlan {
    next_id: NodeId,
    bytes: usize,
}

struct PreparedWork {
    effect: Option<effects::Prepared>,
    subscriptions: Option<effects::PreparedSubscriptions>,
}

enum Change {
    Label(SiteRef, Value),
    Click(SiteRef, Value),
    Input(SiteRef, Value),
    Element(SiteRef, Box<Node>),
    Fragment(SiteRef, Fragment),
}

#[derive(Debug, PartialEq, Eq)]
enum ScrollFailure {
    Missing,
    Blocked,
    NotScrollable,
}

#[derive(Debug, PartialEq, Eq)]
struct ScrollDiagnostic {
    id: String,
    reason: ScrollFailure,
}

struct App {
    vm_incarnation: u64,
    scene_revision: u64,
    namespace: String,
    permissions: Vec<String>,
    symbols: glui_bytecode::Symbols,
    template: Rc<Template>,
    plan: ExecutionPlan,
    windows: Rc<RefCell<SystemPreferences>>,
    preferences: SystemPreferences,
    theme: Option<bool>,
    window_theme: Option<bool>,
    tools: tools::Tools,
    slot_trace: Option<SlotTrace>,
    title: String,
    size: (u32, u32),
    vm: Vm,
    model: Value,
    effects: Effects,
    dev: Option<crate::dev::Updates>,
    remount: Option<Remount>,
    deps: Dependencies,
    targets: Vec<Target>,
    layout: Vec<CompiledScope>,
    next_id: NodeId,
    evaluated: Vec<(usize, Value)>,
    pending: Vec<Change>,
    startup: Option<Vec<effects::Prepared>>,
    scene: Scene,
    painter: paint::Painter,
    scroll_diagnostics: Vec<ScrollDiagnostic>,
    hovered: Option<NodeId>,
    focused: Option<NodeId>,
    pressed: Option<NodeId>,
}

pub(super) fn run(
    package: Package,
    dev: Option<crate::dev::Updates>,
    hosts: crate::HostRegistry,
    options: crate::RunOptions,
) -> Result<()> {
    let effects = Effects::new(&package.namespace)?.with_hosts(hosts);
    let mut app = App::new(package, None, 1, effects, "main", SlotTrace::from_env())?;
    if dev.is_some() || std::env::var_os("GLUI_INSPECT").is_some() {
        app.enable_tools();
    }
    app.dev = dev;
    window::run(app, options)
}

pub(super) enum Headless<'a> {
    Smoke(Option<&'a Path>),
    Inspect,
    Snapshot(&'a Path),
    Bench,
}

pub(super) fn headless(
    package: Package,
    path: Option<&Path>,
    mode: Headless<'_>,
    hosts: crate::HostRegistry,
) -> Result<()> {
    let temp = tempfile::tempdir()?;
    let storage = std::env::var_os("GLUI_SMOKE_DIR").map(std::path::PathBuf::from);
    let storage = storage.as_deref().unwrap_or(temp.path());
    let effects = Effects::at(&package.namespace, storage)?.with_hosts(hosts);
    smoke::run(
        App::new(package, None, 1, effects, "main", SlotTrace::from_env())?,
        path,
        storage,
        mode,
    )
}

impl App {
    fn new(
        package: Package,
        preserved: Option<Value>,
        next_id: NodeId,
        effects: Effects,
        key: &str,
        slot_trace: Option<SlotTrace>,
    ) -> Result<Self> {
        Self::new_in(
            package,
            preserved,
            next_id,
            effects,
            key,
            slot_trace,
            Rc::default(),
        )
    }

    fn new_in(
        mut package: Package,
        preserved: Option<Value>,
        next_id: NodeId,
        effects: Effects,
        key: &str,
        slot_trace: Option<SlotTrace>,
        windows: Rc<RefCell<SystemPreferences>>,
    ) -> Result<Self> {
        let assets = std::mem::take(&mut package.assets);
        let mut app = Self::stage(
            package, preserved, next_id, effects, key, slot_trace, windows,
        )?;
        app.commit_startup()?;
        if key == "main" {
            crate::resources::install(
                assets,
                app.permissions
                    .iter()
                    .any(|p| p == "filesystem")
                    .then(|| app.effects.storage()),
            );
        }
        Ok(app)
    }

    fn stage(
        package: Package,
        preserved: Option<Value>,
        next_id: NodeId,
        mut effects: Effects,
        key: &str,
        slot_trace: Option<SlotTrace>,
        windows: Rc<RefCell<SystemPreferences>>,
    ) -> Result<Self> {
        let width = u32::from(package.window.width);
        let height = u32::from(package.window.height);
        ensure!(
            (1..=8192).contains(&width)
                && (1..=8192).contains(&height)
                && width * height <= 16_777_216,
            "window exceeds surface budget"
        );
        effects.set_permissions(&package.permissions);
        let mut vm = Vm::new(package.program)?;
        let plan = vm.verify_execution_plan(&package.template)?;
        verify_runtime_support(&package.template, vm.program())?;
        let deps = Dependencies::new(vm.program());
        let targets = Target::compile(&package.template, vm.program());
        let layout = CompiledScope::compile(&package.template);
        vm.begin();
        let (model, command) = if let Some(model) = preserved {
            (model, None)
        } else {
            let initial = vm.call(vm.program().init, &[])?;
            split_transition(&vm, initial)?
        };
        let template = Rc::new(package.template);
        let mut app = Self {
            vm_incarnation: 1,
            scene_revision: 0,
            namespace: package.namespace,
            permissions: package.permissions,
            symbols: package.symbols,
            template: Rc::clone(&template),
            plan,
            preferences: windows.borrow().clone(),
            windows: Rc::clone(&windows),
            theme: None,
            window_theme: None,
            tools: tools::Tools::default(),
            slot_trace,
            title: package.window.title,
            size: (width, height),
            vm,
            model,
            effects,
            dev: None,
            remount: None,
            deps,
            targets,
            layout,
            next_id,
            evaluated: Vec::new(),
            pending: Vec::new(),
            startup: Some(Vec::new()),
            scene: Scene::default(),
            painter: paint::Painter::default(),
            scroll_diagnostics: Vec::new(),
            hovered: None,
            focused: None,
            pressed: None,
        };
        app.mount(&template, app.model.clone(), Mount::Startup(command))?;
        app.platform("window_id", key)?;
        app.deliver_preferences(&windows.borrow(), true)?;
        Ok(app)
    }

    fn receive_preferences(&mut self, next: &SystemPreferences) -> Result<bool> {
        // Publish before delivery: even a paused window can be the source of a new window.
        if *self.windows.borrow() != *next {
            self.windows.borrow_mut().clone_from(next);
        }
        self.apply_preferences(next)
    }

    fn apply_preferences(&mut self, next: &SystemPreferences) -> Result<bool> {
        if self.tools.paused() {
            self.tools.pending_preferences = (next != &self.preferences).then(|| next.clone());
            return Ok(false);
        }
        if next == &self.preferences {
            return Ok(false);
        }
        self.deliver_preferences(next, false)?;
        self.preferences.clone_from(next);
        Ok(true)
    }

    fn deliver_preferences(&mut self, next: &SystemPreferences, initial: bool) -> Result<()> {
        self.painter.set_system_high_contrast(next.high_contrast);
        self.painter.set_system_locale(&next.locale);
        if initial || self.preferences.reduced_motion != next.reduced_motion {
            self.platform(
                "motion",
                if next.reduced_motion {
                    "reduced"
                } else {
                    "full"
                },
            )?;
        }
        if initial || self.preferences.locale != next.locale {
            self.platform("locale", &next.locale)?;
        }
        if initial || self.preferences.high_contrast != next.high_contrast {
            self.platform(
                "contrast",
                if next.high_contrast { "high" } else { "normal" },
            )?;
        }
        if initial || self.preferences.accent != next.accent {
            let accent = next
                .accent
                .map_or_else(String::new, |rgb| format!("#{rgb:06x}"));
            self.platform("accent", &accent)?;
        }
        if initial || self.preferences.color_scheme != next.color_scheme {
            if let Some(dark) = next.color_scheme.or(self.window_theme) {
                self.apply_theme(dark)?;
            } else if !initial {
                self.apply_theme(false)?;
            }
        }
        Ok(())
    }

    fn apply_theme(&mut self, dark: bool) -> Result<bool> {
        if self.theme == Some(dark) {
            return Ok(false);
        }
        self.painter.set_system_dark(dark);
        self.event("theme", if dark { "dark" } else { "light" })?;
        self.theme = Some(dark);
        Ok(true)
    }

    // Rejected reloads and failed native windows must never issue startup writes.
    fn commit_startup(&mut self) -> Result<()> {
        let startup = self.startup.take().expect("staging initialization");
        self.effects.submit_startup(startup)?;
        if let Some(trace) = &mut self.slot_trace {
            trace.commit_startup();
        }
        self.apply_focus();
        Ok(())
    }

    fn secondary<T>(
        &self,
        key: &str,
        create: impl FnOnce(&Self) -> Result<T>,
    ) -> Result<(Self, T)> {
        ensure!(
            !key.is_empty() && key != "main",
            "secondary window needs a distinct ID"
        );
        let package = Package {
            namespace: self.namespace.clone(),
            permissions: self.permissions.clone(),
            template: (*self.template).clone(),
            program: self.vm.program().clone(),
            window: glui_bytecode::Window {
                title: self.title.clone(),
                width: self.size.0 as u16,
                height: self.size.1 as u16,
            },
            symbols: self.symbols.clone(),
            assets: Default::default(),
        };
        let mut child = Self::stage(
            package,
            None,
            1,
            self.effects.replacement(&self.namespace)?,
            key,
            self.slot_trace.as_ref().map(|trace| trace.window(key)),
            Rc::clone(&self.windows),
        )?;
        let window = create(&child)?;
        child.commit_startup()?;
        if self.tools.enabled() {
            child.enable_tools();
        }
        Ok((child, window))
    }

    fn mount(&mut self, template: &Template, model: Value, mode: Mount) -> Result<()> {
        let mut scene = Scene::default();
        scene.derived.resize(self.deps.candidates.len(), None);
        let count = self.vm.program().slots.len();
        let mut values = vec![None; count];
        for slot in self.plan.blocks[0].iter().map(root_slot) {
            let _eval = self.painter.profile().enter(Stage::SlotEval);
            let value = self
                .vm
                .call_slot(slot, &model, |input| {
                    scene.derived[root_input(input)].as_ref().unwrap()
                })
                .with_context(|| format!("mounting slot {slot}"))?;
            if self.vm.slot_used_random() {
                self.deps.observe_random(slot);
            }
            if self.vm.program().slots[slot].kind == SlotKind::Derived {
                scene.derived[slot] = Some(value);
            } else {
                values[slot] = Some(value);
            }
        }
        let subscriptions = match mode {
            Mount::Startup(_) => self.evaluate_subscriptions(&model)?,
            Mount::Replay => None,
        };

        let mut next_id = self.next_id;
        let mut budget = budget::Budget::new(0, 0)?;
        let mut root = ScopeState::default();
        root.offsets.reserve(template.subs[0].sites.len() + 1);
        for (i, spec) in template.subs[0].sites.iter().enumerate() {
            let site = SiteRef::root(i);
            let start = scene.nodes.len();
            let parent = spec.parent.map(|p| root.offsets[p]);
            root.offsets.push(start);
            match &spec.content {
                Content::Element { .. } => {
                    let mut cache = Vec::new();
                    let content = compose::element(template, site, None, &mut budget, |slot| {
                        let value = values[slot].as_ref().context("missing UI binding")?;
                        if matches!(self.targets[slot], Target::Modifier { .. }) {
                            cache.push(value.clone());
                        }
                        Ok(Some(value))
                    })?;
                    if !cache.is_empty() {
                        scene.modifiers.insert(site, cache);
                    }
                    scene
                        .nodes
                        .push(content.node(next_id, Identity::Root, parent));
                    next_id += 1;
                }
                Content::Fragment { slot, shape } => {
                    let value = values[*slot].as_ref().context("missing UI binding")?;
                    let tree = Fragment::plan(
                        &mut self.vm,
                        &mut next_id,
                        &scene.nodes,
                        start..start,
                        parent,
                        *shape,
                        value,
                        &mut budget,
                    )?;
                    values[*slot] = None;
                    tree.mount(&mut scene.nodes);
                }
                Content::Branch { .. } | Content::Keyed { .. } => unreachable!(),
            }
        }
        scene.bytes = budget.bytes();
        root.offsets.push(scene.nodes.len());
        scene.scopes.resize_with(self.layout.len(), || None);
        scene.scopes[0] = Some(root);
        scene.reindex();
        if !scene.derived.is_empty() || scene.scopes.iter().flatten().any(|s| !s.params.is_empty())
        {
            self.deps.check_retained(&scene)?;
        }
        let work = match mode {
            Mount::Startup(command) => {
                Some(self.prepare_work(command.as_ref(), subscriptions.as_ref())?)
            }
            Mount::Replay => None,
        };

        self.publish_mount(model, scene, next_id, work);
        Ok(())
    }

    fn publish_mount(
        &mut self,
        model: Value,
        scene: Scene,
        next_id: NodeId,
        work: Option<PreparedWork>,
    ) {
        let previous = std::mem::replace(&mut self.model, model);
        if work.is_none() {
            self.save_live(previous);
        }
        self.scene = scene;
        self.next_id = next_id;
        self.scene_revision += 1;
        if let Some(work) = work {
            self.publish_work(work);
        }
    }

    fn activate(&mut self, id: NodeId) -> Result<()> {
        if self.tools.paused() {
            return Ok(());
        }
        let msg = self
            .scene
            .node(id)
            .and_then(|node| node.click.clone())
            .context("stale click target")?;
        self.vm.begin();
        self.update(msg)
    }

    fn input(&mut self, id: NodeId, text: Rc<String>) -> Result<()> {
        if self.tools.paused() {
            return Ok(());
        }
        let change = self
            .scene
            .node(id)
            .and_then(|node| node.input.as_ref())
            .context("stale input target")?;
        self.vm.begin();
        let msg = self.vm.apply(change, &[&Value::Text(text)])?;
        self.update(msg)
    }

    fn update(&mut self, msg: Value) -> Result<()> {
        if self.slot_trace.is_some() {
            self.traced_update(msg)
        } else {
            self.update_inner(msg, &mut ())
        }
    }

    // Keep scratch capacity, but never retain rejected values, trees or frame counts.
    fn transaction(&mut self, run: impl FnOnce(&mut Self) -> Result<()>) -> Result<()> {
        let mut before = None;
        self.painter
            .profile()
            .count(|counts| before = Some(*counts));
        let result = run(self);
        if result.is_err() {
            self.evaluated.clear();
            self.pending.clear();
            self.deps.dirty_mask.fill(false);
            self.deps.candidates.fill(None);
            self.deps.dirty.clear();
            if let Some(before) = before {
                self.painter.profile().count(|counts| *counts = before);
            }
        }
        result
    }

    fn update_inner(&mut self, msg: Value, observer: &mut impl Observer) -> Result<()> {
        self.transaction(|app| {
            let _update = app.painter.profile().enter(Stage::Update);
            let start = app.tools.enabled().then(Instant::now);
            let transition = app.vm.call(app.vm.program().update, &[&app.model, &msg])?;
            let (next, command) = split_transition(&app.vm, transition)?;
            let (plan, subscriptions) = app.plan(&next, true, observer)?;
            let work = app.prepare_work(command.as_ref(), subscriptions.as_ref())?;
            let event = start.map(|_| app.describe_event(&msg, command.as_ref()));
            let commit = observer.turn().map(|_| Instant::now());
            app.publish(next, plan, observer);
            app.publish_work(work);
            if let Some(start) = commit {
                observer.turn().unwrap().commit_us = start.elapsed().as_micros() as u64;
            }
            app.apply_focus();
            if let (Some(start), Some(event)) = (start, event) {
                app.record(event, start.elapsed());
            }
            Ok(())
        })
    }

    fn evaluate_subscriptions(&mut self, model: &Value) -> Result<Option<Value>> {
        self.vm
            .program()
            .subscriptions
            .map(|id| self.vm.call(id, &[model]))
            .transpose()
    }

    fn plan(
        &mut self,
        next: &Value,
        live: bool,
        observer: &mut impl Observer,
    ) -> Result<(ScenePlan, Option<Value>)> {
        self.deps
            .schedule(&mut self.vm, &self.model, next, observer)?;
        let mut profile = self.painter.profile().clone();
        let before = observer.turn().map(|_| profile.snapshot_or_enable());
        // Verified edges point forward. A single source-order pass therefore
        // sees all causes of a slot before executing it, including direct reads.
        let mut derived_changed = false;
        let deps = &mut self.deps;
        while let Some(slot) = deps.next_dirty(&self.plan.blocks[0]) {
            let derived = matches!(self.targets[slot], Target::Derived);
            if let Some(turn) = observer.turn() {
                turn.scheduled_slots.push(slot);
                if derived {
                    turn.scheduled_derived.push(slot);
                }
                turn.executed_slots.push(slot);
            }
            let value = {
                let _eval = profile.enter(Stage::SlotEval);
                self.vm
                    .call_slot(slot, next, |input| {
                        deps.derived(&self.scene, root_input(input))
                    })
                    .with_context(|| format!("refreshing slot {slot}"))?
            };
            if self.vm.slot_used_random() {
                deps.observe_random(slot);
            }
            if !derived {
                self.evaluated.push((slot, value));
                continue;
            }
            let old = self.scene.derived[slot].as_ref().unwrap();
            match self.vm.same_bounded(old, &value, REUSE_WORK) {
                Some(true) => {
                    if let Some(turn) = observer.turn() {
                        turn.derived_equal_cutoffs += 1;
                    }
                    continue;
                }
                None => {
                    if let Some(turn) = observer.turn() {
                        turn.derived_comparison_unknown += 1;
                    }
                }
                Some(false) => (),
            }
            deps.candidates[slot] = Some(value);
            derived_changed = true;
            Dependencies::enqueue(
                &mut deps.dirty_mask,
                &mut deps.pending_slots,
                &deps.consumers[slot],
            );
        }
        let subscriptions = if live {
            self.evaluate_subscriptions(next)?
        } else {
            None
        };
        let plan = self.materialize(&profile)?;
        if derived_changed {
            self.deps.check_retained(&self.scene)?;
        }
        if let Some(before) = before {
            profile.count(|after| observer.turn().unwrap().measure(&before, after));
        }
        Ok((plan, subscriptions))
    }

    fn materialize(&mut self, profile: &FrameProfile) -> Result<ScenePlan> {
        if self.evaluated.is_empty() {
            return Ok(ScenePlan {
                next_id: self.next_id,
                bytes: self.scene.bytes,
            });
        }
        let mut next_id = self.next_id;
        // Debit all replaced ranges first. A large subtree can move between
        // two slots without exceeding the limit in the finished scene.
        let targets = &self.targets;
        scope::normalize(&mut self.evaluated, targets, &self.layout);
        let same_site =
            |a: &(usize, Value), b: &(usize, Value)| targets[a.0].site() == targets[b.0].site();
        let mut budget =
            budget::Budget::unchanged(&self.scene, &self.layout, targets, &self.evaluated)?;
        budget.profile = profile.clone();
        for group in self.evaluated.chunk_by(same_site) {
            let site = targets[group[0].0].site();
            if let Some(cache) = self.scene.modifiers.get(&site) {
                let old = &self.scene.nodes[self.scene.start(site)];
                let content =
                    compose::element(&self.template, site, Some(old), &mut budget, |slot| {
                        if let Ok(i) = group.binary_search_by_key(&slot, |v| v.0) {
                            return Ok(Some(&group[i].1));
                        }
                        Ok(match targets[slot] {
                            Target::Label(_) => None,
                            Target::Input(_) => old.input.as_ref(),
                            Target::Click(_) => old.click.as_ref(),
                            Target::Modifier { index, .. } => Some(&cache[index]),
                            Target::Fragment(..) | Target::Derived => unreachable!(),
                        })
                    })?;
                ensure!(
                    old.attrs.id == content.attrs.id,
                    "dynamic element id requires a fragment"
                );
                let node = content.node(old.id, Identity::Root, old.parent);
                self.pending.push(Change::Element(site, Box::new(node)));
                continue;
            }
            for (slot, value) in group {
                self.pending.push(match targets[*slot] {
                    Target::Derived => unreachable!("only bindings materialize"),
                    Target::Label(site) => {
                        let node = &self.scene.nodes[self.scene.start(site)];
                        let text = value.text()?;
                        compose::validate_text(node.kind, text, &node.attrs)?;
                        budget.charge_bytes(text.len())?;
                        Change::Label(site, value.clone())
                    }
                    Target::Click(site) => Change::Click(site, value.clone()),
                    Target::Modifier { .. } => unreachable!("dynamic site grouped above"),
                    Target::Input(site) => {
                        compose::validate_input(Some(value))?;
                        Change::Input(site, value.clone())
                    }
                    Target::Fragment(site, shape) => {
                        let _fragment = budget.profile.enter(Stage::Fragment);
                        let parent = self.template.subs[site.sub].sites[site.site]
                            .parent
                            .map(|p| self.scene.scope(site.sub).offsets[p]);
                        let fragment = Fragment::plan(
                            &mut self.vm,
                            &mut next_id,
                            &self.scene.nodes,
                            self.scene.structural_span(&self.layout, site),
                            parent,
                            shape,
                            value,
                            &mut budget,
                        )?;
                        Change::Fragment(site, fragment)
                    }
                });
            }
        }
        Ok(ScenePlan {
            next_id,
            bytes: budget.bytes(),
        })
    }

    fn publish(&mut self, next: Value, plan: ScenePlan, observer: &mut impl Observer) {
        self.scene_revision += 1;
        let _commit = self.painter.profile().enter(Stage::SceneCommit);
        self.model = next;
        self.next_id = plan.next_id;
        self.scene.bytes = plan.bytes;
        if !self.scene.derived.is_empty() {
            for &slot in &self.deps.dirty {
                if let Some(value) = self.deps.candidates[slot].take() {
                    self.scene.derived[slot] = Some(value);
                }
            }
        }
        for (slot, value) in self.evaluated.drain(..) {
            if let Target::Modifier { site, index } = self.targets[slot] {
                self.scene.modifiers.get_mut(&site).unwrap()[index] = value;
            }
        }
        // Commit right-to-left by site: adjacent empty ranges share an offset.
        let mut structural = false;
        let mut interaction = false;
        for change in self.pending.drain(..).rev() {
            if let Some(turn) = observer.turn() {
                turn.observe_change(&change, &self.scene, &mut self.vm);
            }
            match change {
                Change::Label(site, value) => {
                    let index = self.scene.start(site);
                    let node = &mut self.scene.nodes[index];
                    let text = value.text().expect("label already validated");
                    if text != node.text {
                        node.text = text.to_owned();
                        self.painter.invalidate(node.id);
                    }
                }
                Change::Click(site, msg) => {
                    let index = self.scene.start(site);
                    self.scene.nodes[index].click = Some(msg)
                }
                Change::Input(site, change) => {
                    let index = self.scene.start(site);
                    self.scene.nodes[index].input = Some(change)
                }
                Change::Element(site, candidate) => {
                    let index = self.scene.start(site);
                    let node = &mut self.scene.nodes[index];
                    let old = &node.attrs;
                    let new = &candidate.attrs;
                    structural |=
                        old.modal != new.modal || old.anchor.is_some() != new.anchor.is_some();
                    interaction |= old.disabled != new.disabled || old.anchor != new.anchor;
                    let content = node.text != candidate.text || old.content_changed(new);
                    if content || old != new || node.style != candidate.style {
                        self.painter.mark_changed(node.id, content);
                    }
                    *node = *candidate;
                }
                Change::Fragment(site, tree) => {
                    structural |=
                        tree.commit(site, &self.layout, &mut self.scene, &mut self.painter)
                }
            }
        }
        if structural {
            self.scene.reindex();
            self.painter.structure_changed(&self.scene);
        }
        if structural || interaction {
            self.painter.clear_blocked(&self.scene);
            for state in [&mut self.hovered, &mut self.focused, &mut self.pressed] {
                if state.is_some_and(|id| self.scene.blocked(id)) {
                    *state = None;
                }
            }
        }
    }

    fn prepare_work(
        &self,
        command: Option<&Value>,
        subscriptions: Option<&Value>,
    ) -> Result<PreparedWork> {
        let effect = command
            .map(|value| self.effects.prepare(value))
            .transpose()?;
        if let (Some(startup), Some(effect)) = (&self.startup, &effect) {
            Effects::validate_startup(startup.iter().chain([effect]))?;
        }
        let subscriptions = subscriptions
            .map(|value| self.effects.prepare_subscriptions(value))
            .transpose()?;
        Ok(PreparedWork {
            effect,
            subscriptions,
        })
    }

    fn publish_work(&mut self, work: PreparedWork) {
        if let Some(subscriptions) = work.subscriptions {
            self.effects
                .commit_subscriptions(subscriptions, self.startup.is_some());
        }
        if let Some(effect) = work.effect {
            if let Some(startup) = &mut self.startup {
                startup.push(effect);
            } else {
                self.effects.submit_prepared(effect);
            }
        }
    }

    #[cfg(test)]
    fn scroll_diagnostics(&self) -> &[ScrollDiagnostic] {
        &self.scroll_diagnostics
    }

    // Retain failures from the most recent scroll batch, never the requests.
    fn apply_scrolls(&mut self) -> bool {
        if !self.effects.has_scrolls() {
            return false;
        }
        self.scroll_diagnostics.clear();
        self.effects.drain_scrolls(|request| {
            let target = self.scene.nodes.iter().find(|n| n.attrs.id == request.id);
            let reason = match target {
                None => ScrollFailure::Missing,
                Some(node) if self.scene.blocked(node.id) => ScrollFailure::Blocked,
                Some(node) => match request.offset {
                    Some((x, y)) if !self.painter.scroll_to(node.id, x, y) => {
                        ScrollFailure::NotScrollable
                    }
                    Some(_) => return,
                    None => return self.painter.reveal(node.id),
                },
            };
            self.scroll_diagnostics.push(ScrollDiagnostic {
                id: request.id.clone(),
                reason,
            });
        });
        true
    }

    fn apply_focus(&mut self) -> bool {
        if let Some(name) = self.effects.take_focus()
            && let Some(node) = self.scene.nodes.iter().find(|n| n.attrs.id == name)
            && !self.scene.blocked(node.id)
            && !self.painter.is_overlay_hidden(node.id)
        {
            self.focused = Some(node.id);
            return true;
        }
        false
    }

    fn platform(&mut self, name: &str, data: &str) -> Result<()> {
        if self.tools.paused() {
            return self.tools.defer(name, data);
        }
        self.vm.begin();
        for msg in self.effects.platform(name, data, &mut self.vm)? {
            self.update(msg)?;
        }
        Ok(())
    }

    fn event(&mut self, name: &str, data: &str) -> Result<()> {
        if self.tools.paused() {
            if name != "close" {
                return Ok(());
            }
            self.resume_live()?;
        }
        self.vm.begin();
        for msg in self.effects.event(&mut self.vm, name, data)? {
            self.update(msg)?;
        }
        Ok(())
    }

    fn wants_frame(&self) -> bool {
        !self.tools.paused() && self.effects.has_frame()
    }

    fn frame(&mut self, elapsed: Duration) -> Result<()> {
        self.vm.begin();
        for msg in self.effects.frame(&mut self.vm, elapsed)? {
            self.update(msg)?;
        }
        Ok(())
    }

    fn deadline(&self) -> Option<Instant> {
        if self.tools.paused() {
            return self.painter.asset_deadline();
        }
        if !self.tools.deferred.is_empty() {
            return Some(Instant::now());
        }
        self.effects
            .deadline()
            .into_iter()
            .chain(self.dev.as_ref().map(|dev| dev.deadline()))
            .chain(self.painter.asset_deadline())
            .min()
    }

    fn poll_effects(&mut self, until: Instant) -> Result<bool> {
        let mut changed = false;
        // Bound each turn, including chains of immediate effect completions.
        let mut budget = effects::StreamBudget::default();
        for _ in 0..32 {
            self.vm.begin();
            let Some(msg) =
                self.effects
                    .poll_deferred(&mut self.vm, &mut self.tools.deferred, &mut budget)?
            else {
                break;
            };
            self.update(msg)?;
            changed = true;
            // Check only after commit. Queued work retains its immediate deadline.
            if Instant::now() >= until {
                break;
            }
        }
        Ok(self.apply_focus() || changed)
    }

    fn tick(&mut self, input: &mut window::input::Input) -> Result<bool> {
        let changed = self.tick_until(Instant::now() + TURN_BUDGET)?;
        if self.effects.has_scrolls() {
            input.settle_headless(self)?;
            return Ok(true);
        }
        Ok(changed)
    }

    fn tick_until(&mut self, until: Instant) -> Result<bool> {
        let mut changed = self.painter.poll_assets();
        if self.tools.paused() {
            return Ok(changed);
        }
        changed |= self.poll_effects(until)?;
        // Let pending writes and their callbacks settle before replacing the VM.
        if let Some(result) = self
            .dev
            .as_mut()
            .and_then(|dev| dev.poll(self.effects.pending_io()))
        {
            let package = match result {
                Ok(package) => package,
                Err(error) => {
                    eprintln!("{error:#}");
                    self.compiler_error(error);
                    return Ok(true);
                }
            };
            if let Err(error) = self.reload(package) {
                self.handle_error(error);
            }
            changed = true;
        }
        Ok(changed)
    }

    fn reload(&mut self, package: Package) -> Result<()> {
        let schema = &self.vm.program().model_schema;
        let same_authority = package.namespace == self.namespace
            && package.permissions.len() == self.permissions.len()
            && self
                .permissions
                .iter()
                .all(|p| package.permissions.contains(p));
        ensure!(
            same_authority || Rc::strong_count(&self.windows) == 1,
            "Close secondary windows before reloading a change to application identity or permissions."
        );
        let compatible = same_authority
            && !schema.is_empty()
            && schema == &package.program.model_schema
            && !self.model.contains_closure()
            && self.effects.is_idle();
        ensure!(
            compatible || !self.scene.prevent_close(),
            "Save or discard changes before resetting the model."
        );
        let previous = compatible.then(|| self.model.clone());
        let effects = self.effects.replacement(&package.namespace)?;
        let trace = self.slot_trace.as_ref().map(|trace| trace.window("main"));
        let mut next = Self::new_in(
            package,
            previous,
            self.next_id,
            effects,
            "main",
            trace,
            Rc::clone(&self.windows),
        )?;
        next.painter.set_profile(self.painter.profile().clone());
        next.enable_tools();
        next.tools.inherit(&self.tools);
        next.dev = self.dev.take();
        next.remount = Some(if compatible {
            Remount::Preserve
        } else {
            Remount::Reopen
        });
        if compatible {
            next.effects.inherit_lifecycle(&self.effects);
        }
        if compatible && let Some(node) = self.focused.and_then(|id| self.scene.node(id)) {
            let name = &node.attrs.id;
            if !name.is_empty() {
                next.focused = next
                    .scene
                    .nodes
                    .iter()
                    .find(|n| &n.attrs.id == name)
                    .map(|n| n.id);
            }
        }
        next.vm_incarnation = self.vm_incarnation + 1;
        next.scene_revision += self.scene_revision;
        *self = next;
        eprintln!(
            "Glui: reloaded ({})",
            if compatible {
                "model preserved"
            } else {
                "new model"
            }
        );
        Ok(())
    }
}

enum Remount {
    Preserve,
    Reopen,
}

fn split_transition(vm: &Vm, transition: Value) -> Result<(Value, Option<Value>)> {
    if !vm.program().effects {
        return Ok((transition, None));
    }
    Ok((
        transition.field(0)?.clone(),
        Some(transition.field(1)?.clone()),
    ))
}
