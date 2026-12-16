use super::*;
use crate::{MountToken, SemanticsAction, SemanticsActionKind as K, SemanticsRole as R};

#[test]
fn virtual_ids_and_actions_are_scoped_to_a_live_public_generation() -> anyhow::Result<()> {
    use crate::app::{
        Effects, NativeExt,
        input::surface_fixture::{Probe, surface_package},
    };
    let dir = tempfile::tempdir()?;
    let mut p = surface_package();
    let probe = Probe::default();
    probe.0.lock().unwrap().interactive = true;
    let mut hosts = crate::HostRegistry::default();
    hosts.register_surface("panel", probe.clone()).unwrap();
    let effects = Effects::at(&p.namespace, dir.path())?.with_hosts(hosts);
    let mut second = p.template.subs[0].sites[1].clone();
    if let glui_bytecode::Content::Fragment { slot, .. } = &mut second.content {
        *slot = 1;
    }
    p.template.subs[0].sites.push(second);
    let mut slot = p.program.slots[0].clone();
    slot.function = 5;
    p.program.slots.push(slot);
    let mut fixed = p.program.functions[4].clone();
    fixed.name = "second".into();
    fixed
        .code
        .insert(0, glui_bytecode::Op::Text(0, "other".into()));
    p.program.functions.push(fixed);
    let mut app = App::new(p, None, 1, effects, "main", None)?;
    app.painter.prepare(&app.scene, (200, 200), 1.);
    app.prepare_surfaces(Instant::now());
    let id = app.scene.nodes[1].id;
    let mut runs = text::Runs::default();
    let mut nodes = vec![(SemanticId(4), Semantic::new(Role::TextInput))];
    runs.append(&mut nodes, 0, "text", None, TextDirection::LeftToRight);
    let run = nodes[1].0;
    let mut snap = build(
        &app.scene,
        &app.painter,
        &app.title,
        Some(id),
        Rect::new(0., 0., 200., 200.),
        1.,
        &mut runs,
    );
    runs.synthetic.attach(&app, &mut snap, 1.);
    let (token, local) = runs.synthetic.target(snap.focus).unwrap();
    assert_eq!(local, u64::MAX);
    let ids: Vec<_> = snap
        .nodes
        .iter()
        .filter(|(_, n)| n.label() == Some("Virtual"))
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(ROOT.0 > run.0 && run.0 > ids[0].0 && ids[0].0 > ids[1].0);
    runs.reset();
    assert!(runs.synthetic.target(ids[0]).is_none());
    assert!(runs.synthetic.bind((token, local)).0 < ids[1].0);
    let click = || SemanticsAction {
        id: local,
        kind: K::Click,
        value: None,
    };
    let mut input = Input::headless();
    let host = crate::app::smoke::SmokeHost((200, 200));
    assert!(!perform(
        &mut app,
        &mut input,
        &host,
        (token, 0),
        Action::Focus,
        None
    )?);
    assert_eq!(app.focused, None);
    assert!(perform(
        &mut app,
        &mut input,
        &host,
        (token, local),
        Action::Focus,
        None
    )?);
    assert_eq!(app.focused, Some(id));
    assert_eq!(probe.0.lock().unwrap().focus, [true]);
    input.press(&mut app, "x")?;
    assert_eq!(
        probe.0.lock().unwrap().keys,
        [("x".into(), true, false), ("x".into(), false, false)]
    );
    assert_eq!(app.surface_action(token, click()), Some(id));
    app.scene.nodes[0].attrs.extra_mut().a11y_hidden = true;
    assert!(app.surface_action(token, click()).is_none());
    app.scene.nodes[0].attrs.extra_mut().a11y_hidden = false;
    app.scene.nodes[0].attrs.extra_mut().a11y_private = true;
    assert!(app.surface_action(token, click()).is_none());
    app.scene.nodes[0].attrs.extra_mut().a11y_private = false;
    app.scene.modal = Some(2);
    assert!(app.surface_action(token, click()).is_none());
    app.scene.modal = None;
    app.update(glui_vm::Value::string("replacement"))?;
    assert!(app.surface_action(token, click()).is_none());
    assert_eq!(probe.0.lock().unwrap().actions, [local, local]);
    Ok(())
}

type Target = (MountToken, u64);
#[derive(Default)]
pub(super) struct Synthetic {
    issued: u64,
    forward: HashMap<Target, SemanticId>,
    reverse: HashMap<SemanticId, Target>,
}
impl Synthetic {
    pub(super) fn allocate(&mut self) -> SemanticId {
        let id = ROOT
            .0
            .checked_sub(self.issued)
            .and_then(|v| v.checked_sub(1))
            .filter(|&v| v > u64::MAX / 2)
            .expect("synthetic accessibility IDs exhausted");
        self.issued += 1;
        SemanticId(id)
    }
    pub(super) fn clear(&mut self) {
        self.forward.clear();
        self.reverse.clear();
    }
    pub(super) fn target(&self, id: SemanticId) -> Option<Target> {
        self.reverse.get(&id).copied()
    }
    fn bind(&mut self, target: Target) -> SemanticId {
        let id = if let Some(id) = self.forward.get(&target) {
            *id
        } else {
            let id = self.allocate();
            self.forward.insert(target, id);
            id
        };
        self.reverse.insert(id, target);
        id
    }
    pub(super) fn attach(&mut self, app: &App, snapshot: &mut Snapshot, unit: f64) {
        self.reverse.clear();
        if app.scene.surface_indices.is_empty() {
            self.forward.clear();
            return;
        }
        for parent in 1..snapshot.nodes.len() {
            let view = snapshot.nodes[parent].0;
            if view.0 > u64::MAX / 2 {
                continue;
            }
            let Some((token, tree)) = app.surface_semantics(view.0) else {
                continue;
            };
            for node in &tree.nodes {
                self.bind((token, node.id));
            }
            let id = |local| self.forward[&(token, local)];
            snapshot.nodes[parent].1.push_child(id(tree.root));
            if snapshot.focus == view
                && let Some(local) = tree.focused
            {
                snapshot.focus = id(local);
            }
            for node in tree.nodes {
                let mut child = Semantic::new(match node.role {
                    R::Group => Role::Group,
                    R::Grid => Role::Grid,
                    R::Row => Role::Row,
                    R::Cell => Role::GridCell,
                    R::Button => Role::Button,
                    R::Label => Role::Label,
                    R::TextInput => Role::TextInput,
                    R::List => Role::List,
                    R::ListItem => Role::ListItem,
                    R::Slider => Role::Slider,
                });
                if let Some(s) = node.label {
                    child.set_label(s);
                }
                if let Some(s) = node.value {
                    child.set_value(s);
                }
                let r = node.bounds;
                child.set_bounds(Rect::new(
                    r.x0 / unit,
                    r.y0 / unit,
                    r.x1 / unit,
                    r.y1 / unit,
                ));
                for local in node.children {
                    child.push_child(id(local));
                }
                for action in node.actions {
                    child.add_action(match action {
                        K::Focus => Action::Focus,
                        K::Click => Action::Click,
                        K::Increment => Action::Increment,
                        K::Decrement => Action::Decrement,
                        K::SetValue => Action::SetValue,
                    });
                }
                snapshot.nodes.push((id(node.id), child));
            }
        }
        self.forward.retain(|_, id| self.reverse.contains_key(id));
    }
}

pub(super) fn perform(
    app: &mut App,
    input: &mut Input,
    host: &dyn input::Host,
    (token, id): Target,
    action: Action,
    data: Option<ActionData>,
) -> Result<bool> {
    let mut value = None;
    let kind = match action {
        Action::Focus => K::Focus,
        Action::Click => K::Click,
        Action::Increment => K::Increment,
        Action::Decrement => K::Decrement,
        Action::SetValue => {
            value = Some(match data {
                Some(ActionData::Value(s)) if s.len() <= 1 << 20 => s.into_string(),
                Some(ActionData::NumericValue(n)) if n.is_finite() => n.to_string(),
                _ => return Ok(false),
            });
            K::SetValue
        }
        _ => return Ok(false),
    };
    let Some(node) = app.surface_action(token, SemanticsAction { id, kind, value }) else {
        return Ok(false);
    };
    if kind == K::Focus {
        return input.access_focus(app, node, host);
    }
    Ok(true)
}
