use super::*;
use crate::app::{
    Identity, NodeId, Scene, fragment::retained_size, paint::Painter, test_seed::Seed,
};
use glui_bytecode::{
    Kind,
    abi::{Attribute, TUPLE},
};
use std::collections::HashMap;

// The compiler gate supplies two real packages from the same source. Compare
// data, not VM-local function indices or slot-specific error contexts.
#[test]
#[ignore = "requires packages built by scripts/check-compiler.sh"]
fn compiled_view_semantics() -> Result<()> {
    use crate::app::{App, Effects};
    use glui_bytecode::Package;

    let dir = tempfile::tempdir()?;
    let root = std::path::PathBuf::from(std::env::var_os("GLUI_DIFFERENTIAL").unwrap());
    let mount = |mode: &str, model| {
        let bytes = std::fs::read(root.join(format!("semantics-{mode}/application.glui")))?;
        let package = Package::decode(&bytes).map_err(anyhow::Error::msg)?;
        let effects = Effects::at(&package.namespace, dir.path())?;
        App::new(package, model, 1, effects, "test", None)
    };
    let scene = |app: &App| {
        app.scene
            .nodes
            .iter()
            .map(|n| (n.id, n.parent, n.kind, n.text.clone()))
            .collect::<Vec<_>>()
    };
    let mut apps = [mount("template", None)?, mount("fragment", None)?];
    let control = |app: &App, kind, label: &str, index| {
        app.scene
            .nodes
            .iter()
            .filter(|n| n.kind == kind && n.text == label)
            .nth(index)
            .unwrap()
            .id
    };
    for (mode, app) in ["template", "fragment"].into_iter().zip(&mut apps) {
        let both = control(app, Kind::Button, "both", 0);
        let msg = app.scene.node(both).unwrap().click.clone().unwrap();
        app.vm.begin();
        let bad = app.vm.call(app.vm.program().update, &[&app.model, &msg])?;
        let error = mount(mode, Some(bad)).err().expect("mount must trap");
        assert_eq!(error.root_cause().to_string(), "change failed");

        for (label, reason) in [
            ("both", "change failed"),
            ("submit", "submit failed"),
            ("overflow", "integer multiplication overflow"),
            ("assert", "let assert pattern did not match"),
            ("unused", "unexpected evaluation"),
        ] {
            let prior = app.model.clone();
            let visible = scene(app);
            let id = control(app, Kind::Button, label, 0);
            let error = app.activate(id).unwrap_err();
            assert_eq!(error.root_cause().to_string(), reason, "{mode}: {error:#}");
            assert!(app.vm.same(&prior, &app.model)?);
            assert_eq!(scene(app), visible);
            let select = control(app, Kind::Button, "Select", 0);
            app.activate(select)?;
            assert_eq!(app.model.field(2)?.text()?, "click:A");
            assert_eq!(app.scene.nodes[1].text, "click:A");
        }
    }

    let buttons = [0, 1].map(|i| control(&apps[0], Kind::Button, "Select", i));
    let inputs = [0, 1].map(|i| control(&apps[0], Kind::Input, "Select", i));
    let replace = control(&apps[0], Kind::Button, "replace", 0);
    for (id, edit, expected) in [
        (replace, None, "click:A"),
        (buttons[0], None, "click:C"),
        (buttons[1], None, "click:B"),
        (inputs[0], Some("one"), "input:C:one"),
        (inputs[1], Some("two"), "input:B:two"),
        (inputs[0], None, "submit:C"),
        (inputs[1], None, "submit:B"),
    ] {
        let [template, fragment] = &mut apps;
        for app in [&mut *template, &mut *fragment] {
            if let Some(text) = edit {
                app.input(id, text.to_owned().into())?;
                assert_eq!(app.scene.node(id).unwrap().text, text);
            } else {
                app.activate(id)?;
            }
            assert_eq!(app.scene.nodes[1].text, expected);
            assert_eq!(app.model.field(2)?.text()?, expected);
        }
        assert!(template.vm.same(&template.model, &fragment.model)?);
        assert_eq!(scene(template), scene(fragment));
    }
    Ok(())
}

fn decorate(node: Value, key: &str, value: &str) -> Value {
    let attr = variant(
        Attribute::Attribute as u16,
        vec![Value::string(key), Value::string(value)],
    );
    variant(ViewTag::Decorated as u16, vec![node, attr])
}

fn container(tag: ViewTag, children: Vec<Value>) -> Value {
    variant(tag as u16, vec![list(children)])
}

#[test]
fn dashboard_transitions() {
    run_dashboard(true);
}

#[test]
#[ignore = "release FrameProfile harness without interleaved reference paints"]
fn profile_dashboard() {
    run_dashboard(false);
}

fn run_dashboard(parity: bool) {
    use crate::app::{FrameProfile, Stage::*};
    let mut program = runtime().0.program().clone();
    program.functions[1].code = vec![Op::Closure(1, 2, vec![0, 1]), Op::Return(1)];
    let row = &mut program.functions[2];
    row.arity = 2;
    row.registers = 6;
    row.code.clear();
    for i in 0..4 {
        let r = i + 2;
        row.code.extend([
            Op::Field(r, 0, i),
            Op::MakeVariant(r, ViewTag::Text as u16, vec![r]),
            Op::MakeVariant(r, ViewTag::Styled as u16, vec![r, 1]),
        ]);
    }
    row.code.extend([
        Op::List(0, vec![2, 3, 4, 5], None),
        Op::MakeVariant(0, ViewTag::Row as u16, vec![0]),
        Op::Return(0),
    ]);
    let mut vm = Vm::new(program).unwrap();
    let style = list(vec![variant(Utility::Gap as u16, vec![Value::Int(4)])]);
    let rows: Vec<_> = (0..1000)
        .map(|i| {
            let cells = variant(
                TUPLE,
                vec![
                    Value::string(format!("Project {i}")),
                    Value::string(format!("Owner {}", i % 60)),
                    Value::string(format!("${}", i * 13)),
                    Value::string(if i % 2 == 0 { "Active" } else { "Paused" }),
                ],
            );
            let render = vm.call(1, &[&cells, &style]).unwrap();
            variant(TUPLE, vec![Value::Int(i), render])
        })
        .collect();
    let profile = FrameProfile::enabled();
    let mut painter = Painter::default();
    painter.set_profile(profile.clone());
    let mut scene = Scene {
        offsets: vec![0, 0],
        ..Default::default()
    };
    let mut next = 1;
    for (name, skip) in [
        ("mount", 0),
        ("hide", 1000),
        ("restore", 0),
        ("quarter", 250),
        ("refill", 0),
        ("away", 1000),
        ("back", 0),
        ("toolbar", 0),
        ("remove", 0),
    ] {
        vm.begin();
        let text = |s: &str| variant(ViewTag::Text as u16, vec![Value::string(s)]);
        let toolbar = container(
            ViewTag::Row,
            if name == "toolbar" {
                vec![text("Tools")]
            } else {
                vec![]
            },
        );
        let page = if name == "away" {
            text("Settings")
        } else {
            container(ViewTag::Keyed, rows[skip..].to_vec())
        };
        let view = container(ViewTag::Column, vec![toolbar, page]);
        let mut budget = Budget::new(0, 0).unwrap();
        budget.profile = profile.clone();
        let fragment = profile.enter(Fragment);
        let plan = crate::app::fragment::Fragment::plan(
            &mut vm,
            &mut next,
            &scene.nodes,
            scene.range(0),
            None,
            &view,
            &mut budget,
        )
        .unwrap();
        drop(fragment);
        let commit = profile.enter(SceneCommit);
        if plan.commit(0, &mut scene, &mut painter) {
            scene.reindex();
            painter.structure_changed(&scene);
        }
        drop(commit);
        let mut target = anyrender::Scene::new();
        let encode = profile.enter(SceneEncode);
        painter.paint(&scene, &mut target, (1280, 800), 1., None, None, None);
        drop(encode);
        let c = profile.take();
        println!(
            "{name} {:?} {} {}",
            [
                RowEval,
                Fragment,
                SceneCommit,
                Style,
                Taffy,
                Geometry,
                SceneEncode,
                Layout
            ]
            .map(|s| c.us(s)),
            c.nodes_styled,
            c.text_shaped
        );
        if matches!(name, "toolbar" | "remove") {
            assert!(c.nodes_styled <= 1 && painter.refresh_visits() <= 1);
        }
        if matches!(name, "restore" | "refill" | "back") {
            assert_eq!(c.text_shaped, 0);
        }
        if parity {
            painter.assert_fresh(&scene, (1280, 800), 1.);
        }
    }
}

fn resolved(scene: &Scene) -> Vec<crate::app::style::Resolved> {
    let mut styles = Vec::new();
    for node in &scene.nodes {
        styles.push(
            node.style
                .resolve(node.parent.map(|p| &styles[p]), 0, 640., false),
        );
    }
    styles
}

// Use stable parent IDs, not preorder offsets. Count equal names independently
// of their positions so inserting an unrelated sibling cannot affect a match.
#[derive(PartialEq, Eq, Hash, Debug)]
enum Slot {
    Named(String, usize),
    Other(Identity),
}

type Ids = HashMap<(Option<NodeId>, Slot), (Kind, NodeId)>;

fn check_scene(scene: &Scene, prior: &Ids, first_new: NodeId, step: usize) -> Ids {
    assert_eq!(scene.index.len(), scene.nodes.len());
    assert_eq!(scene.range(0), 0..scene.nodes.len());
    let mut ids = Ids::new();
    let mut ancestors = Vec::new();
    let mut occurrences = HashMap::new();
    for (i, node) in scene.nodes.iter().enumerate() {
        assert_eq!(scene.index.get(&node.id), Some(&i));
        assert_eq!(node.parent.is_none(), i == 0);
        while ancestors.last().copied() != node.parent {
            let closed: usize = ancestors
                .pop()
                .expect("parent must be an earlier, open ancestor");
            if let Some(row) = &scene.nodes[closed].render {
                row.assert_range(&scene.nodes[closed..i]);
            }
        }
        ancestors.push(i);
        let parent = node.parent.map(|p| scene.nodes[p].id);
        let slot = if matches!(node.identity, Identity::Position(_)) && !node.attrs.id.is_empty() {
            let count = occurrences.entry((parent, &node.attrs.id)).or_insert(0);
            *count += 1;
            Slot::Named(node.attrs.id.clone(), *count)
        } else {
            Slot::Other(node.identity.clone())
        };
        let key = (parent, slot);
        match prior.get(&key) {
            Some(&(kind, id)) if kind == node.kind => {
                assert_eq!(node.id, id, "step {step}: {key:?}")
            }
            _ => assert!(node.id >= first_new, "recycled ID at step {step}: {key:?}"),
        }
        assert!(ids.insert(key, (node.kind, node.id)).is_none());
    }
    for i in ancestors {
        if let Some(row) = &scene.nodes[i].render {
            row.assert_range(&scene.nodes[i..]);
        }
    }
    ids
}

#[test]
fn fuzz_incremental_fragments_against_fresh_mounts() {
    let mut seed = Seed(0xa45e_0019);
    let mut program = runtime().0.program().clone();
    // Capture a whole row so some renders change while neighbors remain reusable.
    program.functions[1].code = vec![Op::Closure(1, 2, vec![0]), Op::Return(1)];
    program.functions[2].arity = 1;
    program.functions[2].code = vec![Op::Return(0)];
    let mut vm = Vm::new(program).unwrap();
    let handler = vm.call(0, &[]).unwrap();
    let mut scene = Scene::default();
    let mut painter = Painter::default();
    let mut next = 1;
    let mut ids = Ids::new();
    let mut keys = vec![0, 1, 2];
    let mut revisions = [0; 10];
    let mut names = ["a", "b", "dup", "dup", "", "rows"];
    let mut input = true;
    let mut expanded = true;
    for step in 0..200 {
        vm.begin();
        let key = seed.below(revisions.len());
        match seed.below(9) {
            0 => keys.clear(),
            1 if !keys.is_empty() => {
                keys.remove(seed.below(keys.len()));
            }
            2 => keys.reverse(),
            3 => {
                let len = names.len();
                names.swap(seed.below(len), seed.below(len));
            }
            4 => input = !input,
            5 => expanded = !expanded,
            6 => {
                let name = names
                    .iter_mut()
                    .find(|n| matches!(**n, "a" | "renamed"))
                    .unwrap();
                *name = if *name == "a" { "renamed" } else { "a" };
            }
            _ => {
                if !keys.contains(&key) {
                    keys.insert(seed.below(keys.len() + 1), key);
                }
                revisions[key] += 1;
            }
        }
        let mut children = Vec::new();
        for (pos, &name) in names.iter().enumerate() {
            let child = match name {
                "rows" => {
                    let mut rows = Vec::new();
                    for &k in &keys {
                        let label = variant(
                            ViewTag::Text as u16,
                            vec![Value::string(format!("{k}:{}", revisions[k]))],
                        );
                        let row =
                            container(ViewTag::Column, vec![container(ViewTag::Row, vec![label])]);
                        let renderer = vm.call(1, &[&row, &Value::Int(0)]).unwrap();
                        rows.push(variant(
                            TUPLE,
                            vec![Value::string(format!("k{k}")), renderer],
                        ));
                    }
                    container(ViewTag::Keyed, rows)
                }
                "b" if input => variant(
                    ViewTag::Input as u16,
                    vec![
                        Value::string("界"),
                        Value::string(format!("hint {step}")),
                        handler.clone(),
                        Value::Int(step),
                    ],
                ),
                "" => container(
                    ViewTag::Row,
                    if expanded {
                        vec![container(ViewTag::Column, vec![])]
                    } else {
                        vec![]
                    },
                ),
                _ => decorate(
                    variant(ViewTag::Text as u16, vec![Value::string("界e\u{301}")]),
                    "spans",
                    "v1;3,b;3,i",
                ),
            };
            let style = variant(
                Utility::Gap as u16,
                vec![Value::Int((pos + keys.len()) as i64)],
            );
            let styled = variant(ViewTag::Styled as u16, vec![child, list(vec![style])]);
            children.push(if name.is_empty() {
                styled
            } else {
                decorate(styled, "id", name)
            });
        }
        let value = container(ViewTag::Column, children);
        let first_new = next;
        let mut budget = Budget::new(0, 0).unwrap();
        let plan = Fragment::plan(
            &mut vm,
            &mut next,
            &scene.nodes,
            0..scene.nodes.len(),
            None,
            &value,
            &mut budget,
        )
        .unwrap();
        if step == 0 {
            plan.mount(&mut scene.nodes);
            scene.offsets = vec![0, scene.nodes.len()];
        } else {
            plan.commit(0, &mut scene, &mut painter);
        }
        scene.reindex();
        ids = check_scene(&scene, &ids, first_new, step as usize);
        assert_eq!(budget.bytes(), retained_size(&scene.nodes));
        let mut fresh = Scene::default();
        let mut rebuilt = Budget::new(0, 0).unwrap();
        Fragment::plan(&mut vm, &mut 1, &[], 0..0, None, &value, &mut rebuilt)
            .unwrap()
            .mount(&mut fresh.nodes);
        fresh.offsets = vec![0, fresh.nodes.len()];
        fresh.reindex();
        assert_eq!(budget.bytes(), rebuilt.bytes());
        assert_eq!(scene.nodes.len(), fresh.nodes.len());
        assert_eq!(resolved(&scene), resolved(&fresh));
        for (a, b) in scene.nodes.iter().zip(&fresh.nodes) {
            assert_eq!(
                (a.parent, a.kind, &a.identity, &a.text, &a.placeholder),
                (b.parent, b.kind, &b.identity, &b.text, &b.placeholder)
            );
            assert!(a.style == b.style && a.attrs == b.attrs);
            assert_eq!(
                (a.click.is_some(), a.input.is_some()),
                (b.click.is_some(), b.input.is_some())
            );
        }
    }
}
