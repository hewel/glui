use crate::resources::ProjectResources;
use crate::time::{Duration, Instant};
use std::{
    cell::RefCell,
    collections::{BTreeMap, HashMap},
    hash::{BuildHasherDefault, Hasher},
    rc::Rc,
    sync::Arc,
};

use anyhow::{Context, Result, ensure};
use glui_bytecode::{
    Content, FragmentShape, Kind, Package, Program, SlotInput, SlotKind, Template,
};
use glui_vm::{ExecutionPlan, Step, Value, Vm};

pub mod access;
pub(crate) mod animation;
mod branch;
pub mod budget;
pub mod canvas;
mod compose;
#[cfg(test)]
mod derived;
pub mod effects;
pub mod events;
pub mod fragment;
pub mod input;
mod keyed;
pub mod matcher;
pub mod paint;
pub mod profile;
pub mod scope;
pub mod style;
pub mod surfaces;
#[cfg(test)]
#[path = "../../test_seed.rs"]
mod test_seed;
mod tools;
pub mod trace;

#[test]
fn playback_defers_window_messages_until_the_next_live_tick() -> Result<()> {
    use effects::MAX_EVENT_DATA;
    use glui_bytecode::Op;

    let mut package = input::editor_package();
    package.program.functions[2].code = vec![
        Op::Text(1, "chat".into()),
        Op::Closure(2, 3, vec![]),
        Op::MakeVariant(3, 15, vec![1, 2]),
        Op::Return(3),
    ];
    let handler = &mut package.program.functions[3];
    handler.arity = 2;
    handler.code = vec![Op::Concat(2, 0, 1), Op::Return(2)];
    let effects = Effects::with_backend(crate::session::Portable::default());
    let mut app = App::new(package, None, 1, effects, "main", None)?;
    let message = |payload: String| WindowMessage {
        sender: "child".into(),
        channel: "chat".into(),
        payload,
    };
    assert!(
        app.window_message(WindowMessage {
            sender: "?".into(),
            ..message(String::new())
        })
        .is_err()
    );
    assert!(
        app.window_message(WindowMessage {
            channel: String::new(),
            ..message(String::new())
        })
        .is_err()
    );
    app.enable_tools();
    app.window_message(message("live".into()))?;
    app.rewind(1)?;
    assert!(
        app.window_message(message("x".repeat(MAX_EVENT_DATA + 1)))
            .is_err()
    );
    let payload = "\"\\".repeat(MAX_EVENT_DATA / 2);
    for _ in 0..63 {
        app.platform("window_opened", "child")?;
    }
    app.window_message(message(payload.clone()))?;
    assert!(app.window_message(message("overflow".into())).is_err());
    assert_eq!(app.model.text()?, "unsaved");
    app.resume_live()?;
    assert_eq!(app.model.text()?, "childlive");
    app.tick_until(Instant::now())?;
    assert_eq!(app.model.text()?, format!("child{payload}"));
    assert!(app.tools.deferred.is_empty());
    Ok(())
}

fn verify_runtime_support(template: &Template) -> Result<()> {
    let mut inherited = vec![false; template.subs.len()];
    for (sub, scope) in template.subs.iter().enumerate() {
        for (index, site) in scope.sites.iter().enumerate() {
            let has_parent = inherited[sub] || site.parent.is_some();
            match &site.content {
                Content::Element {
                    kind: Kind::Surface,
                    ..
                } => anyhow::bail!("surface requires a runtime descriptor"),
                Content::Element {
                    kind, click, input, ..
                } => compose::element_slots(
                    *kind,
                    has_parent,
                    click.is_some(),
                    input.is_some(),
                    index,
                )?,
                Content::Fragment { .. } => (),
                Content::Branch { arms, .. } => {
                    for &arm in arms {
                        inherited[arm] = has_parent;
                    }
                }
                Content::Keyed { row, .. } => inherited[*row] = true,
            }
        }
    }
    Ok(())
}

pub use access::SystemPreferences;
use animation::AnimationClock;
use effects::{Effects, WindowMessage, backend::EffectBackend};

pub trait AppBackend: EffectBackend + Sized {
    fn surface_catalog(&self) -> crate::SurfaceCatalog {
        Default::default()
    }
    fn replacement(&self, namespace: &str) -> Result<Self>;
    fn files(&self) -> Option<Arc<dyn crate::resources::FileReader>>;
    fn preferences() -> SystemPreferences;
    fn report(namespace: &str, error: &str);
    fn export(app: &App<Self>) -> Result<()>;
}
pub use events::Attributes;
pub use fragment::Fragment;
pub use matcher::Identity;
pub use profile::{FrameProfile, Stage};
pub use scope::{CompiledScope, ScopeState, SiteRef};
pub use style::Style;
pub use tools::DevBindings;
use trace::{Observer, TraceSink};
pub type NodeId = u64;

// Non-cryptographic: internal keys and bounded caches with exact hit checks.
pub type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<IdHasher>>;

#[derive(Default)]
pub struct IdHasher(u64);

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

pub const MAX_NODES: usize = 32_768;
pub const REUSE_WORK: usize = 64 * 1024;
pub const MAX_DERIVED_BYTES: usize = 32 << 20;
const MAX_DERIVED_VISITS: usize = 4 << 20;
pub const TURN_BUDGET: Duration = Duration::from_millis(8);

#[derive(Default)]
pub struct Scene {
    pub bytes: usize,
    pub nodes: Vec<Node>,
    pub surface_indices: Vec<usize>,
    pub index: FastMap<NodeId, usize>,
    pub scopes: Vec<Option<ScopeState>>,
    pub modifiers: HashMap<SiteRef, Vec<Value>>,
    pub keyed_lists: HashMap<SiteRef, Value>,
    pub derived: Vec<Option<Value>>,
    pub modal: Option<usize>,
    pub layers: LayerIndex,
    pub has_anchors: bool,
}

#[derive(Default)]
pub struct LayerIndex {
    ordered: Vec<Layer>,
    nodes: Vec<LayerState>,
    modal: Option<usize>,
    trap: Option<usize>,
}

#[derive(Clone, Copy, Default)]
struct LayerState {
    layer: Option<usize>,
    inert: bool,
    inside_modal: bool,
    inside_trap: bool,
}

#[derive(Clone, Copy)]
struct Layer {
    root: usize,
    parent: Option<usize>,
    trigger: Option<usize>,
    outside: events::OutsidePointer,
    restore: bool,
}

impl LayerIndex {
    fn rebuild(&mut self, nodes: &[Node], legacy: &mut Option<usize>, has_layers: bool) {
        use events::{FocusPolicy, LayerKind, OutsidePointer};
        self.ordered.clear();
        self.nodes.clear();
        self.modal = None;
        self.trap = None;
        let mut names = HashMap::new();
        *legacy = None;
        for (i, node) in nodes.iter().enumerate() {
            let inert = node.attrs.inert || node.parent.is_some_and(|p| self.nodes[p].inert);
            self.nodes.push(LayerState {
                inert,
                ..Default::default()
            });
            if inert {
                continue;
            }
            if node.attrs.modal {
                *legacy = Some(i);
            }
            if has_layers && !node.attrs.id.is_empty() {
                names
                    .entry(node.attrs.id.as_str())
                    .and_modify(|v| *v = None)
                    .or_insert(Some(i));
            }
        }
        if !has_layers {
            return;
        }
        let unique = |name: &str| names.get(name).copied().flatten();
        // Walk parent links iteratively. A visited but unresolved node is either
        // on this path (cycle) or already rejected; reject the entire path.
        let mut visited = vec![false; nodes.len()];
        let mut path = Vec::new();
        for (start, node) in nodes.iter().enumerate() {
            if node.attrs.layer.is_none() || visited[start] {
                continue;
            }
            path.clear();
            let mut i = start;
            let parent = loop {
                if visited[i] {
                    break self.nodes[i].layer.map(Some);
                }
                visited[i] = true;
                let attrs = &nodes[i].attrs;
                if attrs.layer.is_none() || unique(&attrs.id) != Some(i) {
                    break None;
                }
                path.push(i);
                if attrs.layer_parent.is_empty() {
                    break Some(None);
                }
                let Some(next) = unique(&attrs.layer_parent) else {
                    break None;
                };
                i = next;
            };
            let Some(mut parent) = parent else { continue };
            for &root in path.iter().rev() {
                let attrs = &nodes[root].attrs;
                let modal = attrs.layer == Some(LayerKind::Modal);
                let index = self.ordered.len();
                if modal {
                    self.modal = Some(root);
                }
                if modal || attrs.focus_policy == Some(FocusPolicy::TrapRestore) {
                    self.trap = Some(root);
                }
                self.ordered.push(Layer {
                    root,
                    parent,
                    trigger: unique(&attrs.layer_trigger),
                    outside: attrs.outside_pointer.unwrap_or(if modal {
                        OutsidePointer::Block
                    } else {
                        OutsidePointer::Pass
                    }),
                    restore: attrs.focus_policy != Some(FocusPolicy::None),
                });
                self.nodes[root].layer = Some(index);
                parent = Some(index);
            }
        }
        // Seed each boundary with its logical descendants, then include their
        // physical subtrees. A trigger is inside for dismissal, not a focus stop
        // in a trapped dialog's background.
        if self.trap.is_none() {
            return;
        }
        for layer in &self.ordered {
            let parent = layer.parent.map(|p| self.nodes[self.ordered[p].root]);
            self.nodes[layer.root].inside_modal =
                self.modal == Some(layer.root) || parent.is_some_and(|p| p.inside_modal);
            self.nodes[layer.root].inside_trap =
                self.trap == Some(layer.root) || parent.is_some_and(|p| p.inside_trap);
        }
        for (i, node) in nodes.iter().enumerate() {
            if let Some(parent) = node.parent {
                let parent = self.nodes[parent];
                self.nodes[i].inside_modal |= parent.inside_modal;
                self.nodes[i].inside_trap |= parent.inside_trap;
            }
        }
    }

    fn inert(&self, index: usize) -> bool {
        self.nodes.get(index).is_some_and(|s| s.inert)
    }

    pub fn outside_modal(&self, index: usize) -> bool {
        self.modal.is_some() && !self.nodes[index].inside_modal
    }

    fn allows_focus(&self, index: usize) -> bool {
        self.trap.is_none() || self.nodes[index].inside_trap
    }
}

pub struct Node {
    pub id: NodeId,
    pub keyed_container: bool,
    pub identity: Identity,
    pub parent: Option<usize>,
    pub kind: Kind,
    pub style: Style,
    pub text: String,
    pub placeholder: String,
    pub click: Option<Value>,
    pub input: Option<Value>,
    pub render: Option<fragment::Row>,
    pub attrs: Attributes,
}

impl Node {
    pub fn selectable(&self) -> bool {
        self.kind == Kind::Text && self.attrs.selectable
    }

    pub fn supports_selection(&self) -> bool {
        self.input.is_some() || self.selectable()
    }

    pub fn control_role(&self) -> bool {
        matches!(
            self.attrs.role.as_str(),
            "button" | "link" | "tab" | "menuitem" | "option" | "checkbox" | "radio" | "switch"
        )
    }

    pub fn pointer_control(&self) -> bool {
        self.kind == Kind::Button
            || self.control_role()
            || matches!(self.attrs.role.as_str(), "combobox" | "slider")
    }

    pub fn press_overlay(&self) -> bool {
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
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.index.get(&id).map(|&i| &self.nodes[i])
    }

    fn top_layer(&self, painter: &paint::Painter) -> Option<Layer> {
        self.layers.ordered.iter().rev().copied().find(|layer| {
            let id = self.nodes[layer.root].id;
            !self.blocked(id) && !painter.is_overlay_hidden(id)
        })
    }

    fn layer_contains(&self, layer: Layer, id: NodeId) -> bool {
        let Some(&target) = self.index.get(&id) else {
            return false;
        };
        if self.layers.inert(target) {
            return false;
        }
        for i in std::iter::successors(Some(target), |&i| self.nodes[i].parent) {
            if i == layer.root || Some(i) == layer.trigger {
                return true;
            }
            let mut parent = self.layers.nodes[i].layer;
            while let Some(index) = parent {
                let ancestor = self.layers.ordered[index];
                if ancestor.root == layer.root {
                    return true;
                }
                parent = ancestor.parent;
            }
        }
        false
    }

    pub fn reindex(&mut self) {
        self.index.clear();
        self.index.reserve(self.nodes.len());
        self.surface_indices.clear();
        self.modal = None;
        self.has_anchors = false;
        let mut has_layers = false;
        let mut has_inert = false;
        for (index, node) in self.nodes.iter().enumerate() {
            self.index.insert(node.id, index);
            if node.kind == Kind::Surface {
                self.surface_indices.push(index);
            }
            self.has_anchors |= node.attrs.anchor.is_some();
            has_layers |= node.attrs.layer.is_some();
            has_inert |= node.attrs.inert;
            if node.attrs.modal {
                self.modal = Some(index);
            }
        }
        if has_layers || has_inert {
            self.layers
                .rebuild(&self.nodes, &mut self.modal, has_layers);
        } else {
            self.layers = LayerIndex::default();
        }
    }
}

#[derive(Default)]
pub struct Dependencies {
    fields: BTreeMap<u16, Vec<usize>>,
    whole: Vec<usize>,
    volatile: Vec<usize>,
    exposed: HashMap<usize, SiteRef>,
    dirty: Vec<usize>,
    consumers: Vec<Vec<usize>>,
    dirty_mask: Vec<bool>,
    pending_slots: std::ops::Range<usize>,
    candidates: Vec<Option<Value>>,
    derived_slots: Vec<(usize, usize)>,
    param_consumers: Vec<Vec<Vec<usize>>>,
    sub_slot_ranges: Vec<std::ops::Range<usize>>,
    staged: branch::Staged,
    rows: keyed::Rows,
    #[cfg(any(test, feature = "test-support"))]
    pub derived_limit: Option<usize>,
}

impl Dependencies {
    pub fn new(program: &Program, template: &Template, targets: &[Target]) -> Self {
        let n = template.subs.len();
        let mut deps = Self {
            param_consumers: template
                .subs
                .iter()
                .map(|s| vec![Vec::new(); s.params.into()])
                .collect(),
            sub_slot_ranges: vec![0..0; n],
            staged: branch::Staged::new(n),
            rows: keyed::Rows::new(program, template),
            ..Default::default()
        };
        deps.staged.bindings.resize(program.slots.len(), None);
        for (index, slot) in program.slots.iter().enumerate() {
            if deps.rows.local(slot.owner) {
                continue;
            }
            if slot.kind == SlotKind::Derived {
                deps.derived_slots.push((index, slot.owner));
            }
            if let Some(fields) = &slot.reads {
                for &field in fields {
                    deps.fields.entry(field).or_default().push(index);
                }
            } else {
                deps.whole.push(index);
            }
        }
        for row in deps.rows.templates.values() {
            for &field in row.model_reads.iter().flatten() {
                deps.fields.entry(field).or_default();
            }
        }
        // Follow only root-to-root edges. The selected path determines which
        // opaque slot needs replay; compiled roots already retain their body.
        let mut opaque = vec![false; n];
        for (sub, scope) in template.subs.iter().enumerate().rev() {
            let Some(root) = scope.sites.first() else {
                continue;
            };
            opaque[sub] = match &root.content {
                Content::Fragment { .. } => true,
                Content::Branch { arms, .. } => arms.iter().any(|&arm| opaque[arm]),
                _ => false,
            };
        }
        for (slot, target) in targets.iter().enumerate() {
            if let Target::Modifier { site, .. } = *target {
                let exposed = match &template.subs[site.sub].sites[site.site].content {
                    Content::Fragment { .. } => true,
                    Content::Branch { arms, .. } => arms.iter().any(|&arm| opaque[arm]),
                    _ => false,
                };
                if exposed {
                    deps.exposed.insert(slot, site);
                }
            }
        }
        if n > 1 || !deps.derived_slots.is_empty() || !deps.exposed.is_empty() {
            let len = program.slots.len();
            deps.consumers.resize_with(len, Vec::new);
            deps.dirty_mask.resize(len, false);
            deps.candidates.resize(len, None);
            deps.dirty.reserve(len);
            for (index, slot) in program.slots.iter().enumerate() {
                if deps.rows.local(slot.owner) {
                    continue;
                }
                let range = &mut deps.sub_slot_ranges[slot.owner];
                if range.end == 0 {
                    range.start = index;
                }
                range.end = index + 1;
                for input in &slot.inputs {
                    match *input {
                        SlotInput::Derived(dep) => deps.consumers[dep].push(index),
                        SlotInput::Param {
                            owner,
                            index: param,
                        } => deps.param_consumers[owner][usize::from(param)].push(index),
                    }
                }
            }
            // Every nonempty child interval immediately follows its selector.
            for (sub, scope) in template.subs.iter().enumerate().rev() {
                for site in &scope.sites {
                    if let Content::Branch { arms, .. } = &site.content {
                        for &arm in arms {
                            deps.sub_slot_ranges[sub].end = deps.sub_slot_ranges[sub]
                                .end
                                .max(deps.sub_slot_ranges[arm].end);
                        }
                    }
                }
            }
        }
        deps
    }

    pub fn input<'a>(&'a self, scene: &'a Scene, input: &SlotInput) -> &'a Value {
        match *input {
            SlotInput::Derived(slot) => self.candidates[slot]
                .as_ref()
                .unwrap_or_else(|| scene.derived[slot].as_ref().expect("active derived input")),
            SlotInput::Param { owner, index } => {
                &self.staged.scopes[owner]
                    .as_ref()
                    .unwrap_or_else(|| scene.scope(owner))
                    .params[usize::from(index)]
            }
        }
    }

    fn check_retained(&self, scene: &Scene) -> Result<()> {
        let limit = MAX_DERIVED_BYTES;
        #[cfg(any(test, feature = "test-support"))]
        let limit = self.derived_limit.unwrap_or(limit);
        let values = self
            .derived_slots
            .iter()
            .filter(|&&(_, sub)| !self.staged.outgoing[sub])
            .filter_map(|&(i, _)| self.candidates[i].as_ref().or(scene.derived[i].as_ref()))
            .chain(
                scene
                    .scopes
                    .iter()
                    .enumerate()
                    .filter(|(sub, _)| !self.staged.outgoing[*sub])
                    .filter_map(|(sub, scope)| self.staged.scopes[sub].as_ref().or(scope.as_ref()))
                    .flat_map(|scope| &scope.params),
            )
            .chain(scene.keyed_lists.iter().filter_map(|(site, list)| {
                (!self.staged.outgoing[site.sub] && !self.staged.keyed_lists.contains_key(site))
                    .then_some(list)
            }))
            .chain(self.staged.keyed_lists.values());
        Value::retained_bytes_many(values, limit, MAX_DERIVED_VISITS)
            .context("derived retained memory or traversal limit exceeded")?;
        Ok(())
    }

    fn enqueue(
        mask: &mut [bool],
        pending: &mut std::ops::Range<usize>,
        users: &[usize],
        exposed: &HashMap<usize, SiteRef>,
        scene: &Scene,
        template: &Template,
    ) {
        // Both subscription lists and consumer lists are built in slot order.
        if let Some(&first) = users.first() {
            pending.start = pending.start.min(first);
            pending.end = pending.end.max(users[users.len() - 1] + 1);
            for &slot in users {
                mask[slot] = true;
                if let Some(&site) = exposed.get(&slot)
                    && scene.scopes[site.sub].is_some()
                {
                    let root = scene.active_root(site);
                    if let Content::Fragment { slot, .. } =
                        template.subs[root.sub].sites[root.site].content
                    {
                        mask[slot] = true;
                        pending.start = pending.start.min(slot);
                        pending.end = pending.end.max(slot + 1);
                    }
                }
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

    fn schedule(
        &mut self,
        vm: &mut Vm,
        previous: &Value,
        next: &Value,
        scene: &Scene,
        template: &Template,
        observer: &mut impl Observer,
    ) -> Result<()> {
        self.dirty.clear();
        self.pending_slots = self.dirty_mask.len()..0;
        self.rows.begin();
        let mut seed = |users: &[usize]| {
            if self.dirty_mask.is_empty() {
                self.dirty.extend_from_slice(users);
            } else {
                Self::enqueue(
                    &mut self.dirty_mask,
                    &mut self.pending_slots,
                    users,
                    &self.exposed,
                    scene,
                    template,
                );
            }
        };
        seed(&self.volatile);
        if !self.whole.is_empty() || self.rows.whole {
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
            self.rows.whole_changed = true;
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
                if !self.rows.templates.is_empty() {
                    self.rows.changed_fields.push(field);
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
pub enum Target {
    Derived,
    Label(SiteRef),
    Click(SiteRef),
    Input(SiteRef),
    // Dense dynamic modifier index; static attributes consume no storage.
    Modifier { site: SiteRef, index: usize },
    Fragment(SiteRef, FragmentShape),
    Select(SiteRef),
    Keyed(SiteRef),
}

impl Target {
    fn compile(template: &Template, program: &Program) -> Vec<Self> {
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
                    Content::Branch { selector, .. } => targets[selector] = Self::Select(site),
                    Content::Keyed { list, .. } => targets[list] = Self::Keyed(site),
                }
                for (index, slot) in spec
                    .modifiers
                    .iter()
                    .filter_map(compose::dynamic_slot)
                    .enumerate()
                {
                    targets[slot] = Self::Modifier { site, index };
                }
            }
        }
        targets
    }

    fn structural(self) -> bool {
        matches!(self, Self::Fragment(..) | Self::Select(_) | Self::Keyed(_))
    }

    fn site(self) -> SiteRef {
        match self {
            Self::Derived => unreachable!("derived slots have no UI site"),
            Self::Label(site)
            | Self::Click(site)
            | Self::Input(site)
            | Self::Modifier { site, .. }
            | Self::Select(site)
            | Self::Keyed(site)
            | Self::Fragment(site, _) => site,
        }
    }
}

pub enum Mount {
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
    Branch(SiteRef, usize, Fragment),
}

#[derive(Debug, PartialEq, Eq)]
pub enum ScrollFailure {
    Missing,
    Blocked,
    NotScrollable,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ScrollDiagnostic {
    pub id: String,
    pub reason: ScrollFailure,
}

pub struct WindowGroup {
    pub windows: Rc<RefCell<SystemPreferences>>,
    pub resources: Arc<ProjectResources>,
}

impl Default for WindowGroup {
    fn default() -> Self {
        Self {
            windows: Rc::default(),
            resources: ProjectResources::empty(),
        }
    }
}

pub struct App<B> {
    pub resources: Arc<ProjectResources>,
    pub vm_incarnation: u64,
    pub scene_revision: u64,
    pub namespace: String,
    pub permissions: Vec<String>,
    pub symbols: glui_bytecode::Symbols,
    pub template: Rc<Template>,
    pub plan: ExecutionPlan,
    pub windows: Rc<RefCell<SystemPreferences>>,
    pub preferences: SystemPreferences,
    pub(crate) clock: AnimationClock,
    host_paused: bool,
    animation_wake_pending: bool,
    mount_epoch: u64,
    system_reduced_motion: bool,
    pub theme: Option<bool>,
    pub window_theme: Option<bool>,
    pub tools: tools::Tools,
    pub slot_trace: Option<Box<dyn TraceSink>>,
    pub title: String,
    pub size: (u32, u32),
    pub vm: Vm,
    pub model: Value,
    pub effects: Effects<B>,
    pub remount: Option<Remount>,
    pub deps: Dependencies,
    pub targets: Vec<Target>,
    pub layout: Vec<CompiledScope>,
    pub next_id: NodeId,
    evaluated: Vec<(usize, Value)>,
    pending: Vec<Change>,
    startup: Option<Vec<effects::Prepared>>,
    pub scene: Scene,
    pub painter: paint::Painter,
    pub scroll_diagnostics: Vec<ScrollDiagnostic>,
    pub hovered: Option<NodeId>,
    pub focused: Option<NodeId>,
    pub pressed: Option<NodeId>,
}

impl<B: AppBackend> App<B> {
    pub fn new(
        package: Package,
        preserved: Option<Value>,
        next_id: NodeId,
        effects: Effects<B>,
        key: &str,
        slot_trace: Option<Box<dyn TraceSink>>,
    ) -> Result<Self> {
        Self::new_in(
            package,
            preserved,
            next_id,
            effects,
            key,
            slot_trace,
            WindowGroup {
                windows: Rc::new(RefCell::new(B::preferences())),
                resources: ProjectResources::empty(),
            },
        )
    }

    pub fn new_in(
        mut package: Package,
        preserved: Option<Value>,
        next_id: NodeId,
        effects: Effects<B>,
        key: &str,
        slot_trace: Option<Box<dyn TraceSink>>,
        group: WindowGroup,
    ) -> Result<Self> {
        let assets = std::mem::take(&mut package.assets);
        let mut app = Self::stage(package, preserved, next_id, effects, key, slot_trace, group)?;
        app.commit_startup()?;
        app.publish_resources(assets);
        Ok(app)
    }

    pub(crate) fn publish_resources(&self, assets: std::collections::BTreeMap<String, Vec<u8>>) {
        let files = self
            .permissions
            .iter()
            .any(|p| p == "filesystem")
            .then(|| self.effects.backend().files())
            .flatten();
        self.resources.replace(assets, files);
    }

    pub fn stage(
        package: Package,
        preserved: Option<Value>,
        next_id: NodeId,
        mut effects: Effects<B>,
        key: &str,
        slot_trace: Option<Box<dyn TraceSink>>,
        WindowGroup { windows, resources }: WindowGroup,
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
        effects.surfaces.configure(
            &package.namespace,
            key,
            effects.backend().surface_catalog(),
            effects.backend().wakeup().clone(),
        );
        let mut vm = Vm::new(package.program)?;
        let plan = vm.verify_execution_plan(&package.template)?;
        verify_runtime_support(&package.template)?;
        let targets = Target::compile(&package.template, vm.program());
        let deps = Dependencies::new(vm.program(), &package.template, &targets);
        let layout = CompiledScope::compile(&package.template);
        vm.begin();
        let (model, command) = if let Some(model) = preserved {
            (model, None)
        } else {
            let initial = vm.call(vm.program().init, &[])?;
            split_transition(&vm, initial)?
        };
        let mut template = package.template;
        style::link_keyframes(&mut template);
        let template = Rc::new(template);
        let mut app = Self {
            vm_incarnation: 1,
            scene_revision: 0,
            namespace: package.namespace,
            permissions: package.permissions,
            symbols: package.symbols,
            template: Rc::clone(&template),
            plan,
            preferences: windows.borrow().clone(),
            clock: AnimationClock::new(Instant::now()),
            host_paused: false,
            animation_wake_pending: false,
            mount_epoch: 0,
            system_reduced_motion: windows.borrow().reduced_motion,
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
            remount: None,
            deps,
            targets,
            layout,
            next_id,
            evaluated: Vec::new(),
            pending: Vec::new(),
            startup: Some(Vec::new()),
            scene: Scene::default(),
            painter: paint::Painter::new(Arc::clone(&resources)),
            resources,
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

    pub fn receive_preferences(&mut self, next: &SystemPreferences) -> Result<bool> {
        // Publish before delivery: even a paused window can be the source of a new window.
        if *self.windows.borrow() != *next {
            self.windows.borrow_mut().clone_from(next);
        }
        self.apply_preferences(next)
    }

    pub fn apply_preferences(&mut self, next: &SystemPreferences) -> Result<bool> {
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

    pub fn apply_theme(&mut self, dark: bool) -> Result<bool> {
        if self.theme == Some(dark) {
            return Ok(false);
        }
        self.painter.set_system_dark(dark);
        self.event("theme", if dark { "dark" } else { "light" })?;
        self.theme = Some(dark);
        Ok(true)
    }

    // Rejected reloads and failed native windows must never issue startup writes.
    pub fn commit_startup(&mut self) -> Result<()> {
        self.preflight_startup()?;
        self.start();
        Ok(())
    }

    pub(super) fn preflight_startup(&self) -> Result<()> {
        self.effects.preflight_startup(
            self.startup
                .as_deref()
                .context("startup already committed")?,
        )
    }

    pub(crate) fn start(&mut self) {
        let startup = self.startup.take().expect("preflighted startup");
        self.activate_surfaces();
        self.effects.start(startup);
        if let Some(trace) = &mut self.slot_trace {
            trace.commit_startup();
        }
        self.apply_focus();
    }

    /// Register host fonts for this window, its reloads and future secondary windows.
    /// Returns the number of font families registered.
    pub fn register_fonts(&mut self, blobs: impl IntoIterator<Item = peniko::Blob<u8>>) -> usize {
        self.painter.register_fonts(blobs)
    }

    pub fn secondary<T>(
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
            WindowGroup {
                windows: Rc::clone(&self.windows),
                resources: Arc::clone(&self.resources),
            },
        )?;
        child.painter.inherit_fonts(&self.painter);
        child.set_dev_bindings(self.dev_bindings());
        let window = create(&child)?;
        child.commit_startup()?;
        if self.tools.enabled() {
            child.enable_tools();
        }
        Ok((child, window))
    }

    pub fn mount(&mut self, template: &Template, model: Value, mode: Mount) -> Result<()> {
        self.transaction(|app| app.mount_inner(template, model, mode))
    }

    fn mount_inner(&mut self, template: &Template, model: Value, mode: Mount) -> Result<()> {
        let mut scene = Scene::default();
        scene.derived.resize(self.deps.candidates.len(), None);
        scene.scopes.resize_with(self.layout.len(), || None);
        self.deps.dirty.clear();
        self.deps.staged.activate(0, Vec::new());
        let profile = self.painter.profile().clone();
        self.evaluate_block(0, true, &model, &profile, &mut ())?;
        let subscriptions = match mode {
            Mount::Startup(_) => self.evaluate_subscriptions(&model)?,
            Mount::Replay => None,
        };

        let mut next_id = self.next_id;
        let mut budget = budget::Budget::new(0, 0)?;
        let tree = Fragment::activate(
            &mut self.vm,
            &mut next_id,
            &[],
            0..0,
            None,
            FragmentShape::Node,
            &mut budget,
            &mut compose::Bindings {
                template,
                layout: &self.layout,
                targets: &self.targets,
                scene: &scene,
                deps: &mut self.deps,
                plan: &self.plan,
                model: &model,
                updates: &[],
            },
            fragment::Activation::Scope(0),
            &mut (),
        )?;
        tree.mount(&mut scene.nodes);
        scene.bytes = budget.bytes();
        scene.reindex();
        if !self.deps.derived_slots.is_empty() || self.layout.len() > 1 {
            self.deps.check_retained(&scene)?;
        }
        let work = match mode {
            Mount::Startup(command) => {
                Some(self.prepare_work(command.as_ref(), subscriptions.as_ref())?)
            }
            Mount::Replay => None,
        };

        if work.is_some() {
            self.preflight_surfaces(&scene, &[])?;
        }
        self.deps.install(&mut scene);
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
        self.mount_epoch += 1;
        self.painter.animations.remount(self.mount_epoch);
        self.scene = scene;
        self.next_id = next_id;
        self.scene_revision += 1;
        if let Some(work) = work {
            self.publish_work(work);
            if self.startup.is_none() {
                self.activate_surfaces();
            }
        }
    }

    pub fn activate(&mut self, id: NodeId) -> Result<()> {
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

    pub fn input(&mut self, id: NodeId, text: Rc<String>) -> Result<()> {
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

    pub fn update(&mut self, msg: Value) -> Result<()> {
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
            self.deps.staged.reset();
            if let Some(before) = before {
                self.painter.profile().count(|counts| *counts = before);
            }
        }
        result
    }

    #[cfg(feature = "test-support")]
    pub fn assert_scratch_clear(&self) {
        assert!(self.pending.is_empty() && self.evaluated.is_empty());
        assert!(self.deps.candidates.iter().all(Option::is_none));
        assert!(self.deps.staged.scopes.iter().all(Option::is_none));
        assert!(self.deps.staged.bindings.iter().all(Option::is_none));
        assert!(self.deps.staged.keyed_lists.is_empty());
    }

    pub fn update_inner(&mut self, msg: Value, observer: &mut impl Observer) -> Result<()> {
        self.transaction(|app| {
            let _update = app.painter.profile().enter(Stage::Update);
            let start = app.tools.enabled().then(Instant::now);
            let transition = app.vm.call(app.vm.program().update, &[&app.model, &msg])?;
            let (next, command) = split_transition(&app.vm, transition)?;
            let (plan, subscriptions) = app.plan(&next, true, observer)?;
            app.preflight_surfaces(&app.scene, &app.pending)?;
            let work = app.prepare_work(command.as_ref(), subscriptions.as_ref())?;
            let event = start.map(|_| app.describe_event(&msg, command.as_ref()));
            let commit = observer.turn().map(|_| Instant::now());
            app.publish(next, plan, observer);
            app.publish_work(work);
            if app.startup.is_none() {
                app.activate_surfaces();
            }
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
        self.deps.schedule(
            &mut self.vm,
            &self.model,
            next,
            &self.scene,
            &self.template,
            observer,
        )?;
        let mut profile = self.painter.profile().clone();
        let before = observer.turn().map(|_| profile.snapshot_or_enable());
        if !self.deps.pending_slots.is_empty() {
            self.evaluate_block(0, false, next, &profile, observer)?;
            if !self.deps.dirty_mask.is_empty() {
                // Includes dirty slots skipped in inactive and outgoing arms.
                self.deps.dirty_mask[self.deps.pending_slots.clone()].fill(false);
            }
        }
        let subscriptions = if live {
            self.evaluate_subscriptions(next)?
        } else {
            None
        };
        self.deps.schedule_captures(
            &self.scene,
            &self.template,
            self.vm.program(),
            &mut self.evaluated,
        );
        let plan = self.materialize(&profile, next, observer)?;
        if self.deps.staged.retained_changed {
            self.deps.check_retained(&self.scene)?;
        }
        if let Some(before) = before {
            profile.count(|after| observer.turn().unwrap().measure(&before, after));
        }
        Ok((plan, subscriptions))
    }

    fn materialize(
        &mut self,
        profile: &FrameProfile,
        next: &Value,
        observer: &mut impl Observer,
    ) -> Result<ScenePlan> {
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
        let mut budget =
            budget::Budget::unchanged(&self.scene, &self.layout, targets, &self.evaluated)?;
        budget.profile = profile.clone();
        let mut remount_end = 0;
        for (site, group) in scope::groups(&self.scene, &self.layout, targets, &self.evaluated) {
            let mut bindings = compose::Bindings {
                template: &self.template,
                layout: &self.layout,
                targets,
                scene: &self.scene,
                deps: &mut self.deps,
                plan: &self.plan,
                model: next,
                updates: group,
            };
            let remount = site.order(&self.layout) < remount_end;
            let parent = |shape| match shape {
                FragmentShape::Node => self.scene.nodes[self.scene.start(site)].parent,
                FragmentShape::Children => {
                    // An empty range has no first node. Its container can be
                    // outside several nested children arms.
                    let mut cur = site;
                    loop {
                        if let Some(p) = self.template.subs[cur.sub].sites[cur.site].parent {
                            break Some(self.scene.scope(cur.sub).offsets[p]);
                        }
                        cur = self.layout[cur.sub].owner.expect("verified children site");
                    }
                }
            };
            let old_range = || {
                let span = self.scene.structural_span(&self.layout, site);
                if remount {
                    span.start..span.start
                } else {
                    span
                }
            };
            if matches!(
                self.template.subs[site.sub].sites[site.site].content,
                Content::Element { .. } | Content::Keyed { .. }
            ) && !group.iter().any(|&(slot, _)| targets[slot].structural())
                && (self.scene.modifiers.contains_key(&site)
                    || group
                        .iter()
                        .any(|&(slot, _)| matches!(targets[slot], Target::Modifier { .. })))
            {
                let old = &self.scene.nodes[self.scene.start(site)];
                let content =
                    bindings.element(site, old.parent.is_some(), Some(old), &mut budget)?;
                if !remount && old.attrs.id != content.attrs.id {
                    remount_end = site.end(&self.layout);
                }
                let node = content.node(old.id, old.identity.clone(), old.parent);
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
                    Target::Modifier { .. } => continue,
                    Target::Input(site) => {
                        compose::validate_input(Some(value))?;
                        Change::Input(site, value.clone())
                    }
                    Target::Select(site) => {
                        let _fragment = budget.profile.enter(Stage::Fragment);
                        let Content::Branch { arms, shape, .. } =
                            &self.template.subs[site.sub].sites[site.site].content
                        else {
                            unreachable!()
                        };
                        let Value::Variant(result) = value else {
                            unreachable!()
                        };
                        let arm = arms[usize::from(result.tag)];
                        let tree = Fragment::activate(
                            &mut self.vm,
                            &mut next_id,
                            &self.scene.nodes,
                            old_range(),
                            parent(*shape),
                            *shape,
                            &mut budget,
                            &mut bindings,
                            fragment::Activation::Scope(arm),
                            observer,
                        )?;
                        Change::Branch(site, arm, tree)
                    }
                    Target::Keyed(site) => {
                        let _fragment = budget.profile.enter(Stage::Fragment);
                        let tree = Fragment::activate(
                            &mut self.vm,
                            &mut next_id,
                            &self.scene.nodes,
                            old_range(),
                            parent(FragmentShape::Node),
                            FragmentShape::Node,
                            &mut budget,
                            &mut bindings,
                            fragment::Activation::Keyed(site, value),
                            observer,
                        )?;
                        Change::Fragment(site, tree)
                    }
                    Target::Fragment(site, shape) => {
                        let _fragment = budget.profile.enter(Stage::Fragment);
                        let fragment = Fragment::plan(
                            &mut self.vm,
                            &mut next_id,
                            &self.scene.nodes,
                            old_range(),
                            parent(shape),
                            shape,
                            value,
                            &mut budget,
                            Some((&bindings, site)),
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
        let first_new = self.next_id;
        self.next_id = plan.next_id;
        self.scene.bytes = plan.bytes;
        self.deps.install(&mut self.scene);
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
                    if old.id != new.id {
                        *node = *candidate;
                        // Descendant splices have committed right-to-left. Only
                        // identity changes for retained nodes: their bytes and
                        // row metadata are already counted in the final budget.
                        let span = self.scene.structural_span(&self.layout, site);
                        for descendant in &mut self.scene.nodes[span] {
                            if descendant.id < first_new {
                                descendant.id = self.next_id;
                                self.next_id += 1;
                            }
                        }
                        structural = true;
                        continue;
                    }
                    structural |=
                        old.layer_changed(new) || old.anchor.is_some() != new.anchor.is_some();
                    interaction |= old.disabled != new.disabled || old.anchor != new.anchor;
                    let content = node.text != candidate.text || old.content_changed(new);
                    if content || old != new || node.style != candidate.style {
                        self.painter.mark_changed(node.id, content);
                    }
                    *node = *candidate;
                }
                Change::Branch(site, arm, tree) => {
                    self.scene.scopes[site.sub]
                        .as_mut()
                        .unwrap()
                        .selected
                        .insert(site.site, arm);
                    tree.commit(site, &self.layout, &mut self.scene, &mut self.painter);
                    structural = true;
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
            Effects::<B>::validate_startup(startup.iter().chain([effect]))?;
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

    #[cfg(any(test, feature = "test-support"))]
    pub fn scroll_diagnostics(&self) -> &[ScrollDiagnostic] {
        &self.scroll_diagnostics
    }

    // Retain failures from the most recent scroll batch, never the requests.
    pub fn apply_scrolls(&mut self) -> bool {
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

    pub fn apply_focus(&mut self) -> bool {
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

    pub fn window_message(&mut self, message: WindowMessage) -> Result<()> {
        if self.tools.paused() {
            return self.tools.defer_window_message(message);
        }
        self.vm.begin();
        for msg in self.effects.window_message(&message, &mut self.vm)? {
            self.update(msg)?;
        }
        Ok(())
    }

    pub fn set_system_reduced_motion(&mut self, reduced: bool) {
        self.system_reduced_motion = reduced;
        if reduced {
            self.animation_wake_pending = false;
        }
        self.painter.set_reduced_motion(reduced);
    }

    pub fn system_reduced_motion(&self) -> bool {
        self.system_reduced_motion
    }

    pub fn platform(&mut self, name: &str, data: &str) -> Result<()> {
        if self.tools.paused() {
            return self.tools.defer(name, data);
        }
        if name == "motion" {
            self.set_system_reduced_motion(data == "reduced");
        }
        self.vm.begin();
        for msg in self.effects.platform(name, data, &mut self.vm)? {
            self.update(msg)?;
        }
        Ok(())
    }

    pub fn event(&mut self, name: &str, data: &str) -> Result<()> {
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

    pub fn wants_frame(&self) -> bool {
        !self.tools.paused() && self.effects.has_frame()
    }

    pub fn frame(&mut self, elapsed: Duration) -> Result<()> {
        self.vm.begin();
        for msg in self.effects.frame(&mut self.vm, elapsed)? {
            self.update(msg)?;
        }
        Ok(())
    }

    pub fn deadline(&self) -> Option<Instant> {
        self.deadline_at(Instant::now())
    }

    pub fn deadline_at(&self, now: Instant) -> Option<Instant> {
        if self.tools.paused() {
            return self.painter.asset_deadline();
        }
        if !self.tools.deferred.is_empty() {
            return Some(now);
        }
        self.effects
            .deadline()
            .into_iter()
            .chain(self.painter.asset_deadline())
            .chain(self.effects.surfaces.deadline())
            .chain(self.animation_deadline(now))
            .min()
    }

    pub fn poll_effects(&mut self, until: Instant) -> Result<bool> {
        self.poll_effects_at(Instant::now(), until)
    }

    pub(crate) fn poll_effects_at(&mut self, now: Instant, until: Instant) -> Result<bool> {
        let mut changed = false;
        // Bound each turn, including chains of immediate effect completions.
        let mut budget = effects::StreamBudget::default();
        for _ in 0..32 {
            self.vm.begin();
            let Some(msg) = self.effects.poll_deferred(
                &mut self.vm,
                &mut self.tools.deferred,
                &mut budget,
                now,
            )?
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

    pub fn tick(&mut self, input: &mut input::Input) -> Result<bool> {
        let changed = self.tick_until(Instant::now() + TURN_BUDGET)?;
        if self.effects.has_scrolls() {
            input.settle_headless(self)?;
            return Ok(true);
        }
        Ok(changed)
    }

    pub fn tick_until(&mut self, until: Instant) -> Result<bool> {
        let mut changed = self.painter.poll_assets();
        if self.tools.paused() {
            return Ok(changed);
        }
        changed |= self.poll_effects(until)?;
        Ok(changed)
    }

    pub(crate) fn same_authority(&self, namespace: &str, permissions: &[String]) -> bool {
        self.namespace == namespace
            && self.permissions.iter().all(|p| permissions.contains(p))
            && permissions.iter().all(|p| self.permissions.contains(p))
    }

    pub fn reload(&mut self, mut package: Package) -> Result<()> {
        let schema = &self.vm.program().model_schema;
        let same_authority = self.same_authority(&package.namespace, &package.permissions);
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
        let assets = std::mem::take(&mut package.assets);
        let mut next = Self::stage(
            package,
            previous,
            self.next_id,
            effects,
            "main",
            trace,
            WindowGroup {
                windows: Rc::clone(&self.windows),
                resources: Arc::clone(&self.resources),
            },
        )?;
        next.painter.inherit_fonts(&self.painter);
        next.painter.set_profile(self.painter.profile().clone());
        next.tools.inherit(&self.tools);
        if next.tools.enabled() {
            next.enable_tools();
        }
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
        next.mount_epoch = self.mount_epoch + 1;
        next.painter.animations.remount(next.mount_epoch);
        next.scene_revision += self.scene_revision;
        next.preflight_replacement(self, compatible)?;
        next.clock = self.clock;
        next.host_paused = self.host_paused;
        next.sync_clock(Instant::now());
        // Drop the outgoing jobs and leases before claiming replacement slots.
        *self = next;
        self.publish_resources(assets);
        self.start();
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

pub enum Remount {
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
