use super::*;
pub(in crate::app) mod keyed;
use SlotKind::{Binding, Derived};
use glui_bytecode::{AttrSource, Function, Modifier, Op, Site, Slot, SubTemplate, ViewTag};

fn variant(tag: u16, fields: Vec<Value>) -> Value {
    Value::variant(tag, fields).unwrap()
}

fn package() -> Package {
    let mut p = window::tests::editor_package();
    p.program.effects = false;
    p.program.subscriptions = None;
    p.program.functions[1].code = vec![Op::Return(1)];
    p
}

fn slot(
    p: &mut Package,
    owner: usize,
    kind: SlotKind,
    reads: Vec<u16>,
    inputs: Vec<SlotInput>,
    code: Vec<Op>,
) -> usize {
    let index = p.program.slots.len();
    p.program.functions.push(Function {
        name: format!("slot{index}"),
        arity: 1 + inputs.len() as u16,
        registers: 4,
        code,
        locations: vec![(0, format!("source{index}"))],
    });
    p.program.slots.push(Slot {
        function: (p.program.functions.len() - 1) as u16,
        kind,
        reads: Some(reads),
        owner,
        inputs,
    });
    index
}

fn field(p: &mut Package, owner: usize, field: u16) -> usize {
    slot(
        p,
        owner,
        Binding,
        vec![field],
        vec![],
        vec![Op::Field(0, 0, field), Op::Return(0)],
    )
}

fn pass(p: &mut Package, owner: usize, kind: SlotKind, input: SlotInput) -> usize {
    slot(p, owner, kind, vec![], vec![input], vec![Op::Return(1)])
}

fn site(parent: Option<usize>, content: Content) -> Site {
    Site {
        parent,
        content,
        modifiers: vec![],
    }
}

fn branch(parent: Option<usize>, selector: usize, arms: Vec<usize>) -> Site {
    site(
        parent,
        Content::Branch {
            selector,
            arms,
            shape: FragmentShape::Node,
        },
    )
}

fn element(parent: Option<usize>, kind: Kind, binding: Option<usize>) -> Site {
    site(
        parent,
        Content::Element {
            kind,
            style: 0,
            text: String::new(),
            placeholder: String::new(),
            binding,
            click: None,
            input: None,
        },
    )
}

fn mount(p: Package, model: Value, dir: &tempfile::TempDir) -> Result<App> {
    let bytes = p.encode()?;
    assert!(bytes.starts_with(b"GLUI\x06"));
    let p = Package::decode(&bytes).map_err(anyhow::Error::msg)?;
    let effects = Effects::at(&p.namespace, dir.path())?;
    App::new(p, Some(model), 1, effects, "branch", None)
}

fn turn(app: &mut App, model: Value) -> Result<trace::Turn> {
    app.vm.begin();
    let mut t = trace::Turn::default();
    app.update_inner(model, &mut t)?;
    assert_eq!(app.scene.bytes, fragment::retained_size(&app.scene.nodes));
    assert_eq!(t.executed_slots, t.scheduled_slots);
    Ok(t)
}

// Each selector wraps its result in an extra field to allow a dirty selector
// to export unchanged values. Both arms have independent trapping model reads.
fn pair() -> Package {
    let mut p = package();
    let selector = slot(
        &mut p,
        0,
        Binding,
        vec![0],
        vec![],
        vec![Op::Field(0, 0, 0), Op::Field(0, 0, 0), Op::Return(0)],
    );
    p.template.subs[0]
        .sites
        .push(branch(Some(0), selector, vec![1, 2]));
    for owner in 1..=2 {
        let param = |index| SlotInput::Param { owner, index };
        let d = pass(&mut p, owner, Derived, param(0));
        let label = pass(&mut p, owner, Binding, SlotInput::Derived(d));
        let stable = pass(&mut p, owner, Derived, param(1));
        let attr = pass(&mut p, owner, Binding, SlotInput::Derived(stable));
        let i = owner as u16;
        let read = slot(
            &mut p,
            owner,
            Binding,
            vec![i],
            vec![],
            vec![Op::Field(0, 0, i), Op::Field(0, 0, 0), Op::Return(0)],
        );
        let mut root = element(None, Kind::Column, None);
        root.modifiers.push(Modifier::Attr(AttrSource::Fixed {
            key: "id".into(),
            value: attr,
        }));
        p.template.subs.push(SubTemplate {
            params: 2,
            sites: vec![
                root,
                element(Some(0), Kind::Text, Some(label)),
                element(Some(0), Kind::Text, Some(read)),
            ],
        });
    }
    p
}

fn model(tag: u16, label: &str, id: &str, read: &str) -> Value {
    let mut fields = vec![
        variant(
            0,
            vec![variant(tag, vec![Value::string(label), Value::string(id)])],
        ),
        Value::Int(0),
        Value::Int(0),
    ];
    fields[1 + usize::from(tag)] = variant(0, vec![Value::string(read)]);
    variant(0, fields)
}

#[test]
fn params_cut_off_independently_and_switch_suppresses_outgoing_traps() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut a = mount(pair(), model(0, "a", "same", "one"), &dir)?;
    let ids = |a: &App| a.scene.nodes.iter().map(|n| n.id).collect::<Vec<_>>();
    let original = ids(&a);
    let stable = a.scene.derived[3].clone().unwrap();
    let equal = variant(
        0,
        vec![
            variant(
                1,
                vec![variant(0, vec![Value::string("a"), Value::string("same")])],
            ),
            variant(0, vec![Value::string("one")]),
            Value::Int(1),
        ],
    );
    assert_eq!(turn(&mut a, equal)?.executed_slots, [0]);
    let t = turn(&mut a, model(0, "b", "same", "one"))?;
    assert_eq!(t.executed_slots, [0, 1, 2]);
    assert_eq!(t.branch_switches, 0);
    assert_eq!(a.scene.nodes[2].text, "b");
    assert_eq!(a.scene.scope(1).params[0].text()?, "b");
    let (Value::Text(old), Some(Value::Text(new))) = (&stable, &a.scene.derived[3]) else {
        panic!()
    };
    assert!(Rc::ptr_eq(old, new));
    assert_eq!(
        turn(&mut a, model(0, "b", "same", "two"))?.executed_slots,
        [5]
    );
    let t = turn(&mut a, model(1, "other", "same", "new"))?;
    assert_eq!(t.executed_slots, [0, 6, 7, 8, 9, 10]);
    assert_eq!(t.selectors_evaluated, [0]);
    assert_eq!(t.branch_switches, 1);
    assert_eq!(ids(&a), original);
    assert_eq!(a.scene.nodes[1].identity, Identity::Position(0));
    assert!(a.scene.scopes[1].is_none());
    assert!(a.scene.derived[1..=5].iter().all(Option::is_none));
    assert!(!a.scene.modifiers.contains_key(&SiteRef { sub: 1, site: 0 }));
    assert_eq!(a.scene.nodes[3].text, "new");
    assert_eq!(
        turn(&mut a, model(0, "fresh", "different", "back"))?.executed_slots,
        [0, 1, 2, 3, 4, 5]
    );
    assert_eq!(a.scene.derived[1].as_ref().unwrap().text()?, "fresh");
    for (node, old) in a.scene.nodes[1..].iter().zip(&original[1..]) {
        assert_ne!(node.id, *old);
    }
    Ok(())
}

#[test]
fn failures_leave_live_roots_offsets_caches_and_trace_intact() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = pair();
    p.program.effects = true;
    let mut a = mount(p, model(0, "old", "same", "stable"), &dir)?;
    let trace = a.attach_trace()?;
    let old = a.scene.index.clone();
    let next_id = a.next_id;
    let invalid = |selector| variant(0, vec![selector, Value::Int(0), Value::Int(0)]);
    let valid = model(1, "next", "same", "changed");
    for (bad, cmd, expected) in [
        (invalid(Value::Int(0)), 0, "slot 0"),
        (
            invalid(variant(0, vec![Value::Int(1)])),
            0,
            "expected a variant",
        ),
        (
            invalid(variant(0, vec![variant(9, vec![])])),
            0,
            "out of range",
        ),
        (
            invalid(variant(0, vec![variant(1, vec![])])),
            0,
            "expected 2 fields",
        ),
        (invalid(valid.field(0)?.clone()), 0, "slot 10"),
        (model(0, "changed", "new-id", "stable"), 999, "effect"),
        (valid.clone(), 999, "effect"),
    ] {
        a.vm.begin();
        let err = a
            .update(variant(0, vec![bad, variant(cmd, vec![])]))
            .unwrap_err();
        assert!(
            format!("{err:#}").to_lowercase().contains(expected),
            "{err:#}"
        );
        assert_eq!(a.next_id, next_id);
        assert_eq!(a.scene.index, old);
        assert_eq!(a.scene.scope(0).selected[&1], 1);
        assert_eq!(a.scene.scope(1).offsets, [1, 2, 3, 4]);
        assert_eq!(a.scene.scope(1).params[0].text()?, "old");
        assert!(a.scene.scopes[2].is_none());
        assert_eq!(a.scene.derived[1].as_ref().unwrap().text()?, "old");
        assert_eq!(a.scene.nodes[2].text, "old");
        assert_eq!(
            a.scene.modifiers[&SiteRef { sub: 1, site: 0 }][0].text()?,
            "same"
        );
        assert!(a.deps.staged.scopes.iter().all(Option::is_none));
        assert!(a.deps.candidates.iter().all(Option::is_none));
    }
    a.update(variant(0, vec![valid, variant(0, vec![])]))?;
    assert_eq!(a.scene.nodes[2].text, "next");
    let record: serde_json::Value = serde_json::from_reader(std::fs::File::open(trace.path())?)?;
    assert_eq!(record["branch_switches"], 1);
    assert_eq!(record["changed_targets"][0], "Branch@1");
    Ok(())
}

pub(in crate::app) fn nested(depth: usize) -> (Package, Value) {
    let mut p = package();
    let mut fields = Vec::new();
    for sub in 0..depth {
        let selector = field(&mut p, sub, sub as u16);
        let b = branch(
            (sub == 0).then_some(0),
            selector,
            vec![sub + 1, 2 * depth - sub],
        );
        if sub == 0 {
            p.template.subs[0].sites.push(b);
        } else {
            p.template.subs.push(SubTemplate {
                params: 1,
                sites: vec![b],
            });
        }
        fields.push(variant(0, vec![Value::string(format!("param{sub}"))]));
    }
    let d = pass(
        &mut p,
        depth,
        Derived,
        SlotInput::Param { owner: 1, index: 0 },
    );
    let label = pass(&mut p, depth, Binding, SlotInput::Derived(d));
    p.template.subs.push(SubTemplate {
        params: 1,
        sites: vec![element(None, Kind::Text, Some(label))],
    });
    for sub in depth + 1..=2 * depth {
        let slot = pass(
            &mut p,
            sub,
            Binding,
            SlotInput::Param {
                owner: sub,
                index: 0,
            },
        );
        p.template.subs.push(SubTemplate {
            params: 1,
            sites: vec![site(
                None,
                Content::Fragment {
                    slot,
                    shape: FragmentShape::Node,
                },
            )],
        });
    }
    p.template.subs[0].sites.extend([
        element(Some(0), Kind::Row, None),
        element(Some(2), Kind::Text, None),
    ]);
    (p, variant(0, fields))
}

#[test]
fn verified_depth_and_inherited_root_position() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (p, model) = nested(glui_bytecode::abi::UI_DEPTH_LIMIT - 2);
    let mut a = mount(p, model.clone(), &dir)?;
    assert_eq!(a.scene.nodes[1].text, "param0");
    assert!(turn(&mut a, model)?.executed_slots.is_empty());

    let (mut p, model) = nested(2);
    let mut root = p.template.subs[0].sites.remove(1);
    root.parent = None;
    p.template.subs[0].sites = vec![root];
    let err = mount(p.clone(), model.clone(), &dir).err().unwrap();
    assert!(err.to_string().contains("root must be a row or column"));
    let mut child = p.template.subs[2].sites.remove(0);
    child.parent = Some(0);
    p.template.subs[2].sites = vec![element(None, Kind::Column, None), child];
    let mut a = mount(p, model, &dir)?;
    let id = a.scene.nodes[0].id;
    let leaf = a.scene.nodes[1].id;
    turn(
        &mut a,
        variant(
            0,
            vec![
                variant(1, vec![column(vec![text("compatible")])]),
                Value::Int(0),
            ],
        ),
    )?;
    assert_eq!(a.scene.nodes[0].id, id);
    assert_eq!(a.scene.nodes[0].identity, Identity::Root);
    assert_eq!(a.scene.nodes[1].id, leaf);
    Ok(())
}

#[test]
fn derived_and_param_updates_replay_opaque_bodies_in_slot_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = package();
    let d = slot(
        &mut p,
        0,
        Derived,
        vec![0],
        vec![],
        vec![Op::Field(0, 0, 0), Op::Return(0)],
    );
    let body = field(&mut p, 0, 1);
    let attr = pass(&mut p, 0, Binding, SlotInput::Derived(d));
    let mut direct = site(
        Some(0),
        Content::Fragment {
            slot: body,
            shape: FragmentShape::Node,
        },
    );
    direct.modifiers.push(Modifier::Attr(AttrSource::Fixed {
        key: "id".into(),
        value: attr,
    }));
    let selector = field(&mut p, 0, 2);
    p.template.subs[0]
        .sites
        .extend([direct, branch(Some(0), selector, vec![1])]);
    let nested = field(&mut p, 1, 1);
    let label = pass(&mut p, 1, Binding, SlotInput::Param { owner: 1, index: 0 });
    let mut arm = site(
        None,
        Content::Fragment {
            slot: nested,
            shape: FragmentShape::Node,
        },
    );
    arm.modifiers.push(Modifier::Attr(AttrSource::Fixed {
        key: "label".into(),
        value: label,
    }));
    p.template.subs.push(SubTemplate {
        params: 1,
        sites: vec![arm],
    });
    let model = |s: &str| {
        variant(
            0,
            vec![
                Value::string(s),
                text("base"),
                variant(0, vec![Value::string(s)]),
            ],
        )
    };
    let mut a = mount(p, model("a"), &dir)?;
    let id = a.scene.nodes[1].id;
    let other = a.scene.nodes[2].id;
    let t = turn(&mut a, model("b"))?;
    assert_eq!(t.executed_slots, [d, body, attr, selector, nested, label]);
    assert_ne!(a.scene.nodes[1].id, id);
    assert_eq!(a.scene.nodes[1].attrs.id, "b");
    assert_eq!(a.scene.nodes[2].id, other);
    assert_eq!(a.scene.nodes[2].attrs.label, "b");
    Ok(())
}

#[test]
fn outer_id_overrides_inner_and_validates_before_publication() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = pair();
    p.template.subs[0].sites[1]
        .modifiers
        .push(Modifier::Attr(AttrSource::Static {
            key: "id".into(),
            value: "fixed".into(),
        }));
    let mut a = mount(p, model(0, "a", "inner", "one"), &dir)?;
    let original = a.scene.index.clone();
    for tag in [0, 1] {
        turn(&mut a, model(tag, "b", "new", "two"))?;
        assert_eq!(a.scene.index, original);
        assert_eq!(a.scene.nodes[1].attrs.id, "fixed");
    }
    let bad = variant(
        0,
        vec![
            variant(0, vec![variant(1, vec![Value::string("b"), Value::Int(0)])]),
            Value::Int(0),
            variant(0, vec![Value::string("two")]),
        ],
    );
    assert!(turn(&mut a, bad).is_err());
    assert_eq!(a.scene.index, original);
    assert_eq!(
        a.scene.modifiers[&SiteRef { sub: 2, site: 0 }][0].text()?,
        "new"
    );
    Ok(())
}

#[test]
fn nested_outer_slots_replay_only_the_exposed_opaque_root() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut p, _) = nested(2);
    let label = field(&mut p, 0, 2);
    p.template.subs[0].sites[1].modifiers.extend([
        Modifier::Attr(AttrSource::Fixed {
            key: "label".into(),
            value: label,
        }),
        Modifier::Attr(AttrSource::Static {
            key: "disabled".into(),
            value: "true".into(),
        }),
    ]);
    p.template.subs[1].sites[0]
        .modifiers
        .push(Modifier::Attr(AttrSource::Static {
            key: "label".into(),
            value: "middle".into(),
        }));
    let model = |arm, outer: &str| {
        variant(
            0,
            vec![
                variant(0, vec![Value::string("compiled")]),
                variant(
                    arm,
                    vec![variant(
                        ViewTag::Button as u16,
                        vec![Value::string("opaque")],
                    )],
                ),
                Value::string(outer),
            ],
        )
    };
    let mut a = mount(p, model(0, "a"), &dir)?;
    assert_eq!(turn(&mut a, model(0, "b"))?.executed_slots, [label]);
    assert_eq!(a.scene.nodes[1].attrs.label, "b");
    turn(&mut a, model(1, "c"))?;
    let id = a.scene.nodes[1].id;
    assert_eq!(a.scene.nodes[1].attrs.label, "c");
    assert!(a.scene.nodes[1].attrs.disabled);
    assert_eq!(turn(&mut a, model(1, "d"))?.executed_slots, [4, label]);
    assert_eq!(a.scene.nodes[1].id, id);
    assert_eq!(a.scene.nodes[1].text, "opaque");
    assert_eq!(a.scene.nodes[1].attrs.label, "d");
    assert!(a.deps.staged.bindings.iter().all(Option::is_none));
    Ok(())
}

#[test]
fn local_children_and_keyed_rows_match_across_arms() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = package();
    p.program.functions[2].code = vec![Op::Closure(0, 3, vec![0]), Op::Return(0)];
    let selector = field(&mut p, 0, 0);
    p.template.subs[0]
        .sites
        .push(branch(Some(0), selector, vec![1, 2]));
    for sub in 1..=2 {
        let list = field(&mut p, sub, 1);
        let keyed = field(&mut p, sub, 2);
        p.template.subs.push(SubTemplate {
            params: 0,
            sites: vec![
                element(None, Kind::Column, None),
                element(Some(0), Kind::Text, None),
                site(
                    Some(0),
                    Content::Fragment {
                        slot: list,
                        shape: FragmentShape::Children,
                    },
                ),
                site(
                    Some(0),
                    Content::Fragment {
                        slot: keyed,
                        shape: FragmentShape::Node,
                    },
                ),
            ],
        });
    }
    let id = field(&mut p, 0, 3);
    p.template.subs[0].sites[1]
        .modifiers
        .push(Modifier::Attr(AttrSource::Fixed {
            key: "id".into(),
            value: id,
        }));
    let model = |tag, items, rows| {
        variant(
            0,
            vec![
                variant(tag, vec![]),
                Value::sequence(items).unwrap(),
                variant(ViewTag::Keyed as u16, vec![Value::sequence(rows).unwrap()]),
                Value::string("a"),
            ],
        )
    };
    let mut a = mount(p, model(0, vec![], vec![]), &dir)?;
    let renderer = a.vm.call(2, &[&text("row")])?;
    let row = |i| variant(0, vec![Value::Int(i), renderer.clone()]);
    turn(
        &mut a,
        model(0, vec![text("a"), text("b")], vec![row(1), row(2)]),
    )?;
    let ids: Vec<_> = a.scene.nodes.iter().map(|n| n.id).collect();
    turn(
        &mut a,
        model(1, vec![text("A"), text("B")], vec![row(2), row(1)]),
    )?;
    assert_eq!(a.scene.scope(2).offsets, [1, 2, 3, 5, 8]);
    for (i, old) in [0, 1, 2, 3, 4, 5, 7, 6].into_iter().enumerate() {
        assert_eq!(a.scene.nodes[i].id, ids[old]);
    }
    assert_eq!(a.scene.nodes[6].parent, Some(5));
    for (name, items, rows) in [
        ("b", vec![text("A"), text("B")], vec![row(2), row(1)]),
        ("c", vec![text("changed")], vec![row(1), row(2), row(3)]),
    ] {
        let old = a.scene.index.clone();
        let mut fields = match model(1, items, rows) {
            Value::Variant(v) => v.fields.clone(),
            _ => unreachable!(),
        };
        fields[3] = Value::string(name);
        let t = turn(&mut a, variant(0, fields))?;
        assert!(
            a.scene.nodes[1..]
                .iter()
                .all(|node| !old.contains_key(&node.id))
        );
        if name == "b" {
            assert_eq!(t.executed_slots, [id]);
        } else {
            assert_eq!(a.scene.nodes[3].text, "changed");
            assert_eq!(a.scene.scope(2).offsets, [1, 2, 3, 4, 8]);
        }
        for node in &a.scene.nodes[a.scene.scope(2).offsets[3] + 1..] {
            assert!(node.render.is_some());
            assert_eq!(node.text, "row");
        }
    }
    Ok(())
}

fn text(s: &str) -> Value {
    variant(ViewTag::Text as u16, vec![Value::string(s)])
}
fn column(items: Vec<Value>) -> Value {
    variant(
        ViewTag::Column as u16,
        vec![Value::sequence(items).unwrap()],
    )
}

#[test]
fn nested_switches_shift_offsets_and_replay_producing_sites() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (p, initial) = nested(3);
    let mut a = mount(p, initial.clone(), &dir)?;
    a.enable_tools();
    let first = a.scene.nodes[1].id;
    let outer = |s| variant(0, vec![Value::string(s)]);
    let inner = |node| {
        variant(
            0,
            vec![outer("param0"), outer("param1"), variant(1, vec![node])],
        )
    };
    let switched = inner(column(vec![text("x"), text("y")]));
    assert_eq!(turn(&mut a, switched)?.executed_slots, [2, 5]);
    assert_ne!(a.scene.nodes[1].id, first);
    assert_eq!(a.scene.scope(0).offsets, [0, 1, 4, 5, 6]);
    for sub in [1, 2, 4] {
        assert_eq!(a.scene.scope(sub).offsets, [1, 4]);
    }
    assert_eq!(a.scene.nodes[5].parent, Some(4));
    assert_eq!(a.inspect()["nodes"][3]["source"], "source5");
    assert_eq!(turn(&mut a, inner(text("leaf")))?.executed_slots, [2, 5]);
    assert_eq!(a.scene.nodes[1].parent, Some(0));
    assert_eq!(a.scene.scope(0).offsets, [0, 1, 2, 3, 4]);
    let off = variant(
        0,
        vec![variant(1, vec![text("off")]), Value::Int(1), Value::Int(1)],
    );
    assert_eq!(turn(&mut a, off)?.executed_slots, [0, 7]);
    assert!(a.scene.scopes[1..6].iter().all(Option::is_none));
    assert_eq!(a.inspect()["nodes"][1]["source"], "source7");
    assert_eq!(turn(&mut a, initial)?.executed_slots, [0, 1, 2, 3, 4]);
    let live = variant(0, vec![outer("live"), outer("param1"), outer("param2")]);
    assert_eq!(turn(&mut a, live)?.executed_slots, [0, 3, 4]);
    let live_id = a.scene.nodes[1].id;
    a.rewind(5)?;
    assert_eq!(a.scene.nodes[1].text, "param0");
    a.debug_key("F9")?;
    assert_eq!(a.inspect()["nodes"][2]["source"], "source5");
    a.debug_key("F9")?;
    a.debug_key("F9")?;
    assert_eq!(a.scene.nodes[1].text, "off");
    a.resume_live()?;
    assert_eq!(a.scene.nodes[1].id, live_id);
    assert_eq!(a.scene.scope(1).params[0].text()?, "live");
    assert_eq!(a.scene.derived[3].as_ref().unwrap().text()?, "live");
    assert_eq!(a.inspect()["nodes"][1]["source"], "source4");
    Ok(())
}

#[test]
fn prospective_limits_and_failed_branch_recovery() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (p, initial) = nested(1);
    let mut a = mount(p, initial, &dir)?;
    let next = |node| variant(0, vec![variant(1, vec![node])]);
    let old = a.scene.nodes[1].id;
    let large = text(&"a".repeat(1 << 20));
    for (node, expected) in [
        (column(vec![text("x"); MAX_NODES - 3]), "scene node"),
        (
            column(vec![large; budget::MAX_BYTES / (1 << 20) + 1]),
            "scene text",
        ),
    ] {
        a.vm.begin();
        let err = a.update(next(node)).unwrap_err();
        assert!(format!("{err:#}").contains(expected), "{err:#}");
        assert_eq!(a.scene.nodes[1].id, old);
        assert_eq!(a.scene.scope(1).params[0].text()?, "param0");
        assert_eq!(a.scene.derived[1].as_ref().unwrap().text()?, "param0");
        assert!(a.scene.scopes[2].is_none());
    }
    turn(&mut a, next(text("recovered")))?;
    assert_eq!(a.scene.nodes[1].text, "recovered");
    Ok(())
}

#[test]
fn active_roots_deduplicate_params_and_deriveds_without_counting_departing_arms() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = pair();
    // Retain the large value only as a parameter and a derived root, not UI text.
    for slot in [2, 7] {
        let f = p.program.slots[slot].function as usize;
        p.program.functions[f].code = vec![Op::Text(0, "small".into()), Op::Return(0)];
    }
    let large = |tag, n| model(tag, &"x".repeat(n), "same", "read");
    let size = MAX_DERIVED_BYTES / 2 + 1;
    let mut a = mount(p, large(0, size), &dir)?;
    turn(&mut a, large(1, size))?;
    assert!(a.scene.derived[1].is_none());
    for tag in [0, 1] {
        a.vm.begin();
        let err = a.update(large(tag, MAX_DERIVED_BYTES)).unwrap_err();
        assert!(err.to_string().contains("derived retained"));
        assert_eq!(a.scene.scope(2).params[0].text()?.len(), size);
        assert_eq!(a.scene.derived[6].as_ref().unwrap().text()?.len(), size);
        assert!(a.scene.scopes[1].is_none());
    }
    turn(&mut a, model(0, "fresh", "same", "back"))?;
    assert_eq!(a.scene.derived[1].as_ref().unwrap().text()?, "fresh");
    Ok(())
}
