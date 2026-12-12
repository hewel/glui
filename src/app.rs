use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
    rc::Rc,
};

use anyhow::{Context, Result, ensure};
use peniko::Color;
use ui_bytecode::{Content, Kind, Package, Program, Template};
use ui_vm::{Value, Vm};

mod fragment;
mod paint;
mod smoke;
mod window;

use fragment::{Fragment, Identity};
type NodeId = u64;

#[derive(Default)]
struct Scene {
    nodes: Vec<Node>,
    index: HashMap<NodeId, usize>,
    // Preorder offset of each compiled site, followed by a sentinel.
    offsets: Vec<usize>,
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
    render: Option<Value>,
}

#[derive(Clone, Copy, PartialEq)]
struct Style {
    bg: Option<Color>,
    hover_bg: Option<Color>,
    color: Option<Color>,
    size: Option<f32>,
    padding: f32,
    gap: f32,
    radius: f32,
    width: Option<f32>,
    height: Option<f32>,
    start: bool,
}

impl From<ui_bytecode::Style> for Style {
    fn from(s: ui_bytecode::Style) -> Self {
        let rgb = |value: u32| {
            let [_, r, g, b] = value.to_be_bytes();
            Color::from_rgb8(r, g, b)
        };
        Self {
            bg: s.bg.map(rgb),
            hover_bg: s.hover_bg.map(rgb),
            color: s.color.map(rgb),
            size: s.size.map(f32::from),
            padding: s.padding.into(),
            gap: s.gap.into(),
            radius: s.radius.into(),
            width: s.width.map(f32::from),
            height: s.height.map(f32::from),
            start: s.start,
        }
    }
}

impl Scene {
    fn node(&self, id: NodeId) -> Option<&Node> {
        self.index.get(&id).map(|&i| &self.nodes[i])
    }

    fn reindex(&mut self) {
        self.index.clear();
        self.index.extend(
            self.nodes
                .iter()
                .enumerate()
                .map(|(index, node)| (node.id, index)),
        );
    }

    fn range(&self, site: usize) -> std::ops::Range<usize> {
        self.offsets[site]..self.offsets[site + 1]
    }
}

#[derive(Default)]
struct Dependencies {
    fields: BTreeMap<u16, Vec<usize>>,
    whole: Vec<usize>,
    dirty: Vec<usize>,
}

impl Dependencies {
    fn new(program: &Program) -> Self {
        let mut deps = Self::default();
        for (index, slot) in program.slots.iter().enumerate() {
            if let Some(fields) = &slot.reads {
                for &field in fields {
                    deps.fields.entry(field).or_default().push(index);
                }
            } else {
                deps.whole.push(index);
            }
        }
        deps
    }

    fn schedule(&mut self, vm: &mut Vm, previous: &Value, next: &Value) -> Result<()> {
        self.dirty.clear();
        if !self.whole.is_empty() {
            if vm.same(previous, next)? {
                return Ok(());
            }
            self.dirty.extend_from_slice(&self.whole);
        }
        for (&field, users) in &self.fields {
            if !vm.same(previous.field(field)?, next.field(field)?)? {
                self.dirty.extend_from_slice(users);
            }
        }
        self.dirty.sort_unstable();
        self.dirty.dedup();
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum Target {
    Label(usize),
    Click(usize),
    Input(usize),
    Fragment(usize),
}

enum Change {
    Label(usize, Value),
    Click(usize, Value),
    Input(usize, Value),
    Fragment(usize, Fragment),
}

struct App {
    title: String,
    size: (u32, u32),
    vm: Vm,
    model: Value,
    deps: Dependencies,
    targets: Vec<Target>,
    next_id: NodeId,
    pending: Vec<Change>,
    scene: Scene,
    painter: paint::Painter,
    hovered: Option<NodeId>,
    focused: Option<NodeId>,
    pressed: Option<NodeId>,
}

pub(super) fn run(package: Package) -> Result<()> {
    window::run(App::new(package)?)
}

pub(super) fn smoke(package: Package, scenario: Option<&Path>) -> Result<()> {
    smoke::run(App::new(package)?, scenario)
}

impl App {
    fn new(package: Package) -> Result<Self> {
        let deps = Dependencies::new(&package.program);
        let mut vm = Vm::new(package.program)?;
        vm.begin();
        let model = vm.call(vm.program().init, &[])?;
        let mut app = Self {
            title: package.window.title,
            size: (package.window.width.into(), package.window.height.into()),
            vm,
            model,
            deps,
            targets: Vec::new(),
            next_id: 1,
            pending: Vec::new(),
            scene: Scene::default(),
            painter: paint::Painter::default(),
            hovered: None,
            focused: None,
            pressed: None,
        };
        app.mount(package.template)?;
        Ok(app)
    }

    fn mount(&mut self, template: Template) -> Result<()> {
        ensure!(!template.sites.is_empty(), "empty UI template");
        let mut targets = vec![None; self.vm.program().slots.len()];
        let mut open = Vec::new();
        for (site, spec) in template.sites.into_iter().enumerate() {
            let start = self.scene.nodes.len();
            let parent = match spec.parent {
                None => {
                    ensure!(site == 0, "multiple UI roots");
                    None
                }
                Some(p) => {
                    while open.last().is_some_and(|&index| index != p) {
                        open.pop();
                    }
                    ensure!(open.last() == Some(&p), "invalid parent at site {site}");
                    Some(self.scene.offsets[p])
                }
            };
            self.scene.offsets.push(start);
            let mut bind = |slot: usize, target| -> Result<Value> {
                let target_slot = targets.get_mut(slot).context("invalid UI binding")?;
                ensure!(
                    target_slot.replace(target).is_none(),
                    "duplicate binding {slot}"
                );
                let function = self.vm.program().slots[slot].function;
                self.vm
                    .call(function, &[&self.model])
                    .with_context(|| format!("mounting slot {slot}"))
            };
            match spec.content {
                Content::Element {
                    kind,
                    style,
                    mut text,
                    placeholder,
                    binding,
                    click,
                    input,
                } => {
                    let container = matches!(kind, Kind::Column | Kind::Row);
                    ensure!(
                        container || parent.is_some(),
                        "root must be a row or column"
                    );
                    ensure!(
                        click.is_some() == matches!(kind, Kind::Button | Kind::Input)
                            && input.is_some() == (kind == Kind::Input),
                        "invalid event binding at site {site}"
                    );
                    if container {
                        open.push(site);
                    }
                    if let Some(slot) = binding {
                        ensure!(!container, "container with text binding");
                        bind(slot, Target::Label(site))?
                            .text()?
                            .clone_into(&mut text);
                    }
                    let click = click.map(|s| bind(s, Target::Click(site))).transpose()?;
                    let input = input.map(|s| bind(s, Target::Input(site))).transpose()?;
                    let style = *template.styles.get(style).context("invalid style index")?;
                    self.scene.nodes.push(Node {
                        id: self.next_id,
                        identity: Identity::Root,
                        parent,
                        kind,
                        text,
                        placeholder,
                        style: style.into(),
                        click,
                        input,
                        render: None,
                    });
                    self.next_id += 1;
                }
                Content::Fragment(slot) => {
                    let value = bind(slot, Target::Fragment(site))?;
                    let tree = Fragment::plan(
                        &mut self.vm,
                        &mut self.next_id,
                        &self.scene.nodes,
                        start..start,
                        parent,
                        &value,
                    )?;
                    tree.mount(&mut self.scene.nodes);
                }
            }
        }
        self.targets = targets
            .into_iter()
            .collect::<Option<_>>()
            .context("unbound UI slot")?;
        self.scene.offsets.push(self.scene.nodes.len());
        self.scene.reindex();
        Ok(())
    }

    fn activate(&mut self, id: NodeId) -> Result<()> {
        let msg = self
            .scene
            .node(id)
            .and_then(|node| node.click.clone())
            .context("stale click target")?;
        self.vm.begin();
        self.update(msg)
    }

    fn input(&mut self, id: NodeId, text: String) -> Result<()> {
        let change = self
            .scene
            .node(id)
            .and_then(|node| node.input.as_ref())
            .context("stale input target")?;
        self.vm.begin();
        let msg = self.vm.apply(change, &[&Value::Text(Rc::new(text))])?;
        self.update(msg)
    }

    fn update(&mut self, msg: Value) -> Result<()> {
        let next = self
            .vm
            .call(self.vm.program().update, &[&self.model, &msg])?;
        self.deps.schedule(&mut self.vm, &self.model, &next)?;
        // Finish all fallible work before publishing either the model or the scene.
        self.pending.clear();
        let mut next_id = self.next_id;
        for &slot in &self.deps.dirty {
            let function = self.vm.program().slots[slot].function;
            let value = self
                .vm
                .call(function, &[&next])
                .with_context(|| format!("refreshing slot {slot}"))?;
            self.pending.push(match self.targets[slot] {
                Target::Label(site) => {
                    value.text()?;
                    Change::Label(site, value)
                }
                Target::Click(site) => Change::Click(site, value),
                Target::Input(site) => Change::Input(site, value),
                Target::Fragment(site) => {
                    let range = self.scene.range(site);
                    let parent = self.scene.nodes[range.start].parent;
                    let fragment = Fragment::plan(
                        &mut self.vm,
                        &mut next_id,
                        &self.scene.nodes,
                        range,
                        parent,
                        &value,
                    )?;
                    Change::Fragment(site, fragment)
                }
            });
        }
        self.model = next;
        self.next_id = next_id;
        // A later fragment may use offsets from the old tree. Commit right-to-left.
        self.pending.sort_unstable_by_key(|change| {
            std::cmp::Reverse(match change {
                Change::Label(site, _)
                | Change::Click(site, _)
                | Change::Input(site, _)
                | Change::Fragment(site, _) => *site,
            })
        });
        let mut structural = false;
        for change in self.pending.drain(..) {
            match change {
                Change::Label(site, value) => {
                    let node = &mut self.scene.nodes[self.scene.offsets[site]];
                    let text = value.text().expect("label already validated");
                    if text != node.text {
                        text.clone_into(&mut node.text);
                        self.painter.invalidate(node.id);
                    }
                }
                Change::Click(site, msg) => {
                    self.scene.nodes[self.scene.offsets[site]].click = Some(msg)
                }
                Change::Input(site, change) => {
                    self.scene.nodes[self.scene.offsets[site]].input = Some(change)
                }
                Change::Fragment(site, tree) => {
                    structural |= tree.commit(site, &mut self.scene, &mut self.painter)
                }
            }
        }
        if structural {
            self.scene.reindex();
            self.painter.structure_changed();
            for state in [&mut self.hovered, &mut self.focused, &mut self.pressed] {
                if state.is_some_and(|id| !self.scene.index.contains_key(&id)) {
                    *state = None;
                }
            }
        }
        Ok(())
    }
}
