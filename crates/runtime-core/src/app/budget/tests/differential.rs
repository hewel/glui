use super::*;
use crate::app::{
    Identity, NodeId, Scene, fragment::retained_size, paint::Painter, paint::fixtures::resolved,
    test_seed::Seed,
};
use glui_bytecode::{
    Kind,
    abi::{Attribute, TUPLE},
};
use std::collections::HashMap;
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
    let layout = fragment_layout();
    let mut scene = Scene {
        scopes: fragment_scopes(0),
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
            scene.own_range(SiteRef::root(0)),
            None,
            FragmentShape::Node,
            &view,
            &mut budget,
            None,
        )
        .unwrap();
        drop(fragment);
        let commit = profile.enter(SceneCommit);
        if plan.commit(SiteRef::root(0), &layout, &mut scene, &mut painter) {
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
    assert_eq!(scene.own_range(SiteRef::root(0)), 0..scene.nodes.len());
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
    let layout = fragment_layout();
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
            FragmentShape::Node,
            &value,
            &mut budget,
            None,
        )
        .unwrap();
        if step == 0 {
            plan.mount(&mut scene.nodes);
            scene.scopes = fragment_scopes(scene.nodes.len());
        } else {
            plan.commit(SiteRef::root(0), &layout, &mut scene, &mut painter);
        }
        scene.reindex();
        ids = check_scene(&scene, &ids, first_new, step as usize);
        assert_eq!(budget.bytes(), retained_size(&scene.nodes));
        let mut fresh = Scene::default();
        let mut rebuilt = Budget::new(0, 0).unwrap();
        Fragment::plan(
            &mut vm,
            &mut 1,
            &[],
            0..0,
            None,
            FragmentShape::Node,
            &value,
            &mut rebuilt,
            None,
        )
        .unwrap()
        .mount(&mut fresh.nodes);
        fresh.scopes = fragment_scopes(fresh.nodes.len());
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
