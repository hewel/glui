use super::*;
use glui_bytecode::{Native, StyleSource, Utility};

fn list(xs: Vec<Value>) -> Value {
    Value::sequence(xs).unwrap()
}
fn tuple(xs: Vec<Value>) -> Value {
    variant(0, xs)
}
fn param(owner: usize) -> SlotInput {
    SlotInput::Param { owner, index: 0 }
}
fn pairs(items: Vec<Value>, keys: Vec<Value>) -> Value {
    tuple(vec![list(items), list(keys)])
}
fn labels(rows: &[(i64, &str)]) -> Value {
    pairs(
        rows.iter().map(|&(_, x)| Value::string(x)).collect(),
        rows.iter().map(|&(k, _)| Value::Int(k)).collect(),
    )
}
fn keyed(list: usize, row: usize) -> Site {
    site(None, Content::Keyed { list, row })
}
fn sub(params: u16, sites: Vec<Site>) -> SubTemplate {
    SubTemplate { params, sites }
}
fn base() -> Package {
    let mut p = package();
    let list = field(&mut p, 0, 0);
    p.template.subs[0].sites = vec![keyed(list, 1)];
    p
}
fn simple() -> Package {
    let mut p = base();
    let label = pass(&mut p, 1, Binding, param(1));
    p.template
        .subs
        .push(sub(1, vec![element(None, Kind::Text, Some(label))]));
    p
}
fn one(rows: &[(i64, &str)]) -> Value {
    tuple(vec![labels(rows)])
}
fn ids(app: &App) -> Vec<NodeId> {
    app.scene.nodes.iter().map(|n| n.id).collect()
}

#[test]
fn compact_row() {
    let size = size_of::<fragment::Row>();
    println!("Row: {size} bytes; Node: {} bytes", size_of::<Node>());
    assert!(size <= 40);
}

#[test]
fn input_edits_follow_keys_across_insertion_reversal_and_removal() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = simple();
    let change = slot(
        &mut p,
        1,
        Binding,
        vec![],
        vec![],
        vec![Op::Closure(0, 3, vec![]), Op::Return(0)],
    );
    let submit = pass(&mut p, 1, Binding, param(1));
    let Content::Element {
        kind, click, input, ..
    } = &mut p.template.subs[1].sites[0].content
    else {
        unreachable!()
    };
    *kind = Kind::Input;
    *click = Some(submit);
    *input = Some(change);
    let mut a = mount(p, one(&[]), &dir)?;
    assert_eq!(a.scene.nodes.len(), 1);
    assert_eq!(turn(&mut a, one(&[(1, "a")]))?.row_slots_executed, 3);
    let first = a.scene.nodes[1].id;
    a.focused = Some(first);
    a.painter.set_preedit(first, "ime".into(), None);
    assert_eq!(
        turn(&mut a, one(&[(2, "b"), (1, "a"), (3, "c")]))?.row_slots_executed,
        6
    );
    let before = ids(&a);
    assert_eq!(
        turn(&mut a, one(&[(3, "c"), (1, "a"), (2, "b")]))?.row_slots_executed,
        0
    );
    assert_eq!(ids(&a), [before[0], before[3], first, before[1]]);
    assert_eq!(
        turn(&mut a, one(&[(1, "edited"), (3, "c")]))?.row_slots_executed,
        3
    );
    assert_eq!(a.scene.nodes[1].id, first);
    assert_eq!(a.scene.nodes[1].text, "edited");
    assert_eq!(a.focused, Some(first));
    assert!(a.painter.is_composing());
    turn(&mut a, one(&[]))?;
    assert_eq!(a.focused, None);
    assert!(!a.painter.is_composing());
    Ok(())
}

#[test]
fn retained_rows_skip_trapping_sentinel_and_trace_only_the_list() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = simple();
    // The tag is a test-only tripwire outside the declared reads.
    p.program.functions[p.program.slots[1].function as usize].code = vec![
        Op::SwitchTag(0, vec![(1, 2)], Some(1)),
        Op::Return(1),
        Op::Panic("row sentinel".into()),
    ];
    let mut a = mount(p, one(&[(1, "a"), (2, "b")]), &dir)?;
    let file = a.attach_trace()?;
    a.vm.begin();
    a.update(variant(1, vec![labels(&[(2, "b"), (1, "a")])]))?;
    let log: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file.path())?)?;
    assert_eq!(log["executed_slots"], serde_json::json!([0]));
    assert_eq!(log["row_slots_executed"], 0);
    assert_eq!(log["rows_reused"], 2);
    let err = turn(&mut a, variant(1, vec![labels(&[(1, "changed")])]))
        .err()
        .unwrap();
    assert!(format!("{err:#}").contains("row sentinel"));
    Ok(())
}

pub(in crate::app) fn captured() -> Package {
    let mut p = package();
    let d = slot(
        &mut p,
        0,
        Derived,
        vec![2],
        vec![],
        vec![Op::Field(0, 0, 2), Op::Field(0, 0, 0), Op::Return(0)],
    );
    let list = field(&mut p, 0, 0);
    let label = slot(
        &mut p,
        1,
        Binding,
        vec![1],
        vec![param(1), SlotInput::Derived(d)],
        vec![
            Op::Field(0, 0, 1),
            Op::Concat(0, 0, 1),
            Op::Concat(0, 0, 2),
            Op::Return(0),
        ],
    );
    p.template.subs = vec![
        sub(0, vec![keyed(list, 1)]),
        sub(1, vec![element(None, Kind::Text, Some(label))]),
    ];
    p
}
fn capture_state(prefix: &str, suffix: &str, cutoff: i64, noise: i64) -> Value {
    tuple(vec![
        labels(&[(1, "x"), (2, "y")]),
        Value::string(prefix),
        tuple(vec![Value::string(suffix), Value::Int(cutoff)]),
        Value::Int(noise),
    ])
}
pub(in crate::app) fn state(prefix: &str, suffix: &str, noise: i64) -> Value {
    capture_state(prefix, suffix, 0, noise)
}

#[test]
fn capture_only_updates_use_committed_lists_and_respect_derived_cutoffs() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut a = mount(captured(), state("a", "b", 0), &dir)?;
    let original = ids(&a);
    let t = turn(&mut a, state("c", "b", 0))?;
    assert!(t.executed_slots.is_empty());
    assert_eq!(t.row_slots_executed, 2);
    assert_eq!(a.scene.nodes[1].text, "cxb");
    let t = turn(&mut a, state("c", "d", 0))?;
    assert_eq!(t.executed_slots, [0]);
    assert_eq!(t.row_slots_executed, 2);
    assert_eq!(a.scene.nodes[2].text, "cyd");
    let t = turn(&mut a, capture_state("c", "d", 1, 0))?;
    assert_eq!(t.derived_equal_cutoffs, 1);
    assert_eq!(t.row_slots_executed, 0);
    assert_eq!(ids(&a), original);
    Ok(())
}

#[test]
fn volatile_and_whole_model_rows_do_not_require_dirty_lists() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for random in [false, true] {
        let mut p = simple();
        if random {
            p.program.functions[p.program.slots[1].function as usize]
                .code
                .insert(0, Op::Native(2, Native::FloatRandom, vec![]));
        } else {
            p.program.slots[1].reads = None;
        }
        let m = |i| tuple(vec![labels(&[(1, "x")]), Value::Int(i)]);
        let mut a = mount(p, m(0), &dir)?;
        for (i, count) in [(1, 1), (1, usize::from(random))] {
            let t = turn(&mut a, m(i))?;
            assert!(t.executed_slots.is_empty());
            assert_eq!(t.row_slots_executed, count);
        }
    }
    Ok(())
}

#[test]
fn branch_param_and_outer_layers_patch_or_remount_the_column_only() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = package();
    let selector = field(&mut p, 0, 0);
    let list = field(&mut p, 1, 1);
    let label = pass(&mut p, 2, Binding, param(1));
    let style = field(&mut p, 1, 2);
    let id = field(&mut p, 0, 3);
    let mut root = branch(None, selector, vec![1]);
    root.modifiers.push(Modifier::Attr(AttrSource::Fixed {
        key: "id".into(),
        value: id,
    }));
    let mut column = keyed(list, 2);
    column
        .modifiers
        .push(Modifier::Style(StyleSource::Dynamic(style)));
    p.template.subs = vec![
        sub(0, vec![root]),
        sub(1, vec![column]),
        sub(
            1,
            vec![
                element(None, Kind::Column, None),
                element(Some(0), Kind::Text, Some(label)),
            ],
        ),
    ];
    let m = |x, gap, id| {
        tuple(vec![
            tuple(vec![Value::string(x)]),
            labels(&[(1, "a"), (2, "b")]),
            Value::sequence(vec![variant(Utility::Gap as u16, vec![Value::Int(gap)])]).unwrap(),
            Value::string(id),
        ])
    };
    let mut a = mount(p, m("old", 1, "a"), &dir)?;
    let initial = ids(&a);
    let t = turn(&mut a, m("new", 1, "a"))?;
    assert_eq!(t.executed_slots, [selector]);
    assert_eq!(t.row_slots_executed, 2);
    assert_eq!(a.scene.nodes[4].text, "new");
    let profile = FrameProfile::enabled();
    a.painter.set_profile(profile.clone());
    assert_eq!(turn(&mut a, m("new", 3, "a"))?.row_slots_executed, 0);
    assert_eq!(profile.take().rows_reused, 0);
    assert_eq!(
        a.scene.nodes[0].style.resolve(None, 0, 300., false).gap_x,
        3.
    );
    assert_eq!(ids(&a), initial);
    assert!(a.scene.nodes[1].attrs.id.is_empty());
    a.focused = Some(initial[2]);
    a.painter.set_preedit(initial[2], "ime".into(), None);
    assert_eq!(turn(&mut a, m("new", 3, "b"))?.row_slots_executed, 0);
    assert!(ids(&a).iter().all(|id| !initial.contains(id)));
    assert!(a.focused.is_none() && !a.painter.is_composing());
    assert_eq!(a.scene.nodes[0].attrs.id, "b");
    a.scene.nodes[1]
        .render
        .as_ref()
        .unwrap()
        .assert_range(&a.scene.nodes[1..3]);
    Ok(())
}

#[test]
fn rerendered_outer_row_retains_reordered_inner_subtrees() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = base();
    let inner = pass(&mut p, 1, Binding, param(1));
    let label = pass(&mut p, 2, Binding, param(2));
    p.template.subs.extend([
        sub(1, vec![keyed(inner, 2)]),
        sub(
            1,
            vec![
                element(None, Kind::Row, None),
                element(Some(0), Kind::Text, Some(label)),
            ],
        ),
    ]);
    let model = |rows: &[(i64, &str)]| tuple(vec![pairs(vec![labels(rows)], vec![Value::Int(1)])]);
    let mut app = mount(p, model(&[(1, "a"), (2, "b")]), &dir)?;
    let before = ids(&app);
    let t = turn(&mut app, model(&[(2, "b"), (1, "a")]))?;
    assert_eq!(t.row_slots_executed, 1);
    assert_eq!(
        ids(&app),
        [
            before[0], before[1], before[4], before[5], before[2], before[3]
        ]
    );
    for start in [2, 4] {
        assert_eq!(app.scene.nodes[start].parent, Some(1));
        assert_eq!(app.scene.nodes[start + 1].parent, Some(start));
    }
    Ok(())
}

#[test]
fn nested_controls_borrow_outer_locals_and_pop_between_siblings() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = base();
    let d = slot(
        &mut p,
        1,
        Derived,
        vec![],
        vec![param(1)],
        vec![Op::Field(1, 1, 0), Op::Return(1)],
    );
    let selector = pass(&mut p, 1, Binding, param(1));
    let children = slot(
        &mut p,
        2,
        Binding,
        vec![],
        vec![param(2)],
        vec![Op::MakeVariant(0, 0, vec![1]), Op::Return(0)],
    );
    let frag = slot(
        &mut p,
        3,
        Binding,
        vec![],
        vec![param(3)],
        vec![
            Op::MakeVariant(0, ViewTag::Text as u16, vec![1]),
            Op::Return(0),
        ],
    );
    let inner = field(&mut p, 2, 1);
    let inner_label = slot(
        &mut p,
        4,
        Binding,
        vec![2],
        vec![SlotInput::Derived(d), param(4)],
        vec![
            Op::Field(0, 0, 2),
            Op::Concat(1, 1, 2),
            Op::Concat(0, 1, 0),
            Op::Return(0),
        ],
    );
    let mut nested = keyed(inner, 4);
    nested.parent = Some(0);
    p.template.subs.extend([
        sub(1, vec![branch(None, selector, vec![2, 5])]),
        sub(
            1,
            vec![
                element(None, Kind::Column, None),
                site(
                    Some(0),
                    Content::Branch {
                        selector: children,
                        arms: vec![3],
                        shape: FragmentShape::Children,
                    },
                ),
                nested,
            ],
        ),
        sub(
            1,
            vec![site(
                None,
                Content::Fragment {
                    slot: frag,
                    shape: FragmentShape::Node,
                },
            )],
        ),
        sub(1, vec![element(None, Kind::Text, Some(inner_label))]),
        sub(1, vec![element(None, Kind::Row, None)]),
    ]);
    let m = |first, tag, suffix| {
        tuple(vec![
            pairs(
                vec![
                    variant(tag, vec![Value::string(first)]),
                    tuple(vec![Value::string("b")]),
                ],
                vec![Value::Int(1), Value::Int(2)],
            ),
            labels(&[(7, "!")]),
            Value::string(suffix),
        ])
    };
    let mut a = mount(p, m("a", 0, "x"), &dir)?;
    assert_eq!(a.scene.nodes[2].text, "a");
    assert_eq!(a.scene.nodes[4].text, "a!x");
    assert_eq!(a.scene.nodes[8].text, "b!x");
    let inner_id = a.scene.nodes[4].id;
    turn(&mut a, m("z", 0, "x"))?;
    assert_eq!(a.scene.nodes[4].text, "z!x");
    assert_eq!(a.scene.nodes[4].id, inner_id);
    let t = turn(&mut a, m("z", 0, "y"))?;
    assert!(t.executed_slots.is_empty());
    assert_eq!(a.scene.nodes[8].text, "b!y");
    turn(&mut a, m("z", 1, "y"))?;
    assert_eq!(a.scene.nodes[1].kind, Kind::Row);
    assert_eq!(a.scene.nodes[5].text, "b!y");
    assert_eq!(a.scene.nodes[5].parent, Some(4));
    assert_eq!(a.scene.keyed_lists.len(), 1);
    assert!(a.scene.scopes[1..].iter().all(Option::is_none));
    assert!(a.scene.derived.iter().all(Option::is_none));
    assert!(a.deps.staged.bindings.iter().all(Option::is_none));
    Ok(())
}

#[test]
fn switching_between_compiled_and_deferred_reconciles_without_reuse() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = package();
    p.program.functions[2].code = vec![Op::Closure(0, 3, vec![0]), Op::Return(0)];
    let selector = field(&mut p, 0, 0);
    let list_slot = field(&mut p, 1, 1);
    let label = pass(&mut p, 2, Binding, param(2));
    let opaque = field(&mut p, 3, 2);
    p.template.subs = vec![
        sub(0, vec![branch(None, selector, vec![1, 3])]),
        sub(0, vec![keyed(list_slot, 2)]),
        sub(1, vec![element(None, Kind::Text, Some(label))]),
        sub(
            0,
            vec![site(
                None,
                Content::Fragment {
                    slot: opaque,
                    shape: FragmentShape::Node,
                },
            )],
        ),
    ];
    let m = |tag, opaque| {
        tuple(vec![
            variant(tag, vec![]),
            labels(&[(1, "compiled")]),
            opaque,
        ])
    };
    let mut a = mount(p, m(0, Value::Int(0)), &dir)?;
    let before = ids(&a);
    let renderer = a.vm.call(2, &[&text("opaque")])?;
    let view = variant(
        ViewTag::Keyed as u16,
        vec![list(vec![tuple(vec![Value::Int(1), renderer])])],
    );
    let profile = FrameProfile::enabled();
    a.painter.set_profile(profile.clone());
    turn(&mut a, m(1, view))?;
    assert_eq!(a.scene.nodes[1].text, "opaque");
    assert!(a.scene.keyed_lists.is_empty());
    assert_eq!(ids(&a), before);
    assert_eq!(turn(&mut a, m(0, Value::Int(0)))?.row_slots_executed, 1);
    assert_eq!(a.scene.nodes[1].text, "compiled");
    assert_eq!(ids(&a), before);
    assert_eq!(profile.take().rows_created, 2);
    Ok(())
}

#[test]
fn malformed_lists_and_late_traps_roll_back_in_production_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = simple();
    p.program.functions[p.program.slots[1].function as usize].code = vec![
        Op::SwitchTag(1, vec![(1, 3)], Some(1)),
        Op::Field(0, 1, 0),
        Op::Return(0),
        Op::Panic("earlier row".into()),
    ];
    let good = tuple(vec![Value::string("ok")]);
    let bad = variant(1, vec![]);
    let i = Value::Int(1);
    let s = Value::string("key");
    let initial = tuple(vec![pairs(vec![good.clone()], vec![s.clone()])]);
    let mut a = mount(p, initial.clone(), &dir)?;
    let before = ids(&a);
    let next = a.next_id;
    for (value, reason) in [
        (i.clone(), "tuple"),
        (tuple(vec![i.clone()]), "tuple"),
        (variant(1, vec![list(vec![]), list(vec![])]), "tuple"),
        (tuple(vec![i.clone(), list(vec![])]), "expected a list"),
        (tuple(vec![list(vec![]), i.clone()]), "expected a list"),
        (pairs(vec![good.clone()], vec![]), "mismatched"),
        (pairs(vec![], vec![i.clone()]), "mismatched"),
        (
            pairs(vec![good.clone()], vec![Value::Bool(false)]),
            "string or integer",
        ),
        (
            pairs(vec![good.clone(); 2], vec![s.clone(); 2]),
            "duplicate sibling key",
        ),
        (
            pairs(vec![good.clone(); 2], vec![i.clone(); 2]),
            "duplicate sibling key",
        ),
        (
            pairs(
                vec![good.clone(), bad.clone(), good.clone()],
                vec![i.clone(), s.clone(), s.clone()],
            ),
            "earlier row",
        ),
        (
            pairs(vec![bad.clone(), good.clone()], vec![i.clone()]),
            "earlier row",
        ),
    ] {
        let err = turn(&mut a, tuple(vec![value])).err().unwrap();
        assert!(format!("{err:#}").contains(reason), "{err:#}");
        assert_eq!(ids(&a), before);
        assert_eq!(a.next_id, next);
        assert_eq!(a.scene.nodes[1].text, "ok");
        assert!(a.vm.same(&a.model, &initial)?);
        assert!(a.vm.same(&a.scene.keyed_lists[&SiteRef::root(0)], initial.field(0)?)?);
        assert!(a.deps.staged.keyed_lists.is_empty());
        assert!(a.deps.staged.bindings.iter().all(Option::is_none));
    }
    turn(
        &mut a,
        tuple(vec![pairs(vec![good.clone(), good], vec![i, s])]),
    )?;
    assert_eq!(a.scene.nodes[2].id, before[1]);
    Ok(())
}

#[test]
fn one_row_budget_spans_all_local_slots() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = simple();
    for _ in 0..245 {
        slot(&mut p, 1, Derived, vec![], vec![], vec![Op::Return(0)]);
        p.program.functions.last_mut().unwrap().registers = 4096;
    }
    let mut a = mount(p, one(&[]), &dir)?;
    let err = turn(&mut a, one(&[(1, "too expensive")])).err().unwrap();
    assert!(
        format!("{err:#}").contains("execution budget exceeded"),
        "{err:#}"
    );
    assert_eq!(a.scene.nodes.len(), 1);
    turn(&mut a, one(&[]))?;
    Ok(())
}

#[test]
fn failed_scene_retention_and_effect_checks_keep_committed_lists() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = simple();
    p.program.effects = true;
    let initial = one(&[(1, "ok")]);
    let mut a = mount(p, initial.clone(), &dir)?;
    let original = ids(&a);
    let next = one(&[(2, "new")]);
    let rejected = |a: &mut App, model, effect, reason| -> Result<()> {
        let err = turn(a, tuple(vec![model, variant(effect, vec![])]))
            .err()
            .unwrap();
        assert!(format!("{err:#}").contains(reason), "{err:#}");
        assert_eq!(ids(a), original);
        assert!(a.vm.same(&a.scene.keyed_lists[&SiteRef::root(0)], initial.field(0)?)?);
        Ok(())
    };
    rejected(&mut a, next.clone(), 999, "invalid Effect")?;
    a.deps.derived_limit = Some(1);
    rejected(&mut a, next.clone(), 0, "derived retained")?;
    a.deps.derived_limit = None;
    let big = Value::string("x".repeat(1 << 20));
    let many = |n, item| {
        tuple(vec![pairs(
            vec![item; n],
            (0..n as i64).map(Value::Int).collect(),
        )])
    };
    rejected(&mut a, many(33, big), 0, "byte limit")?;
    rejected(&mut a, many(MAX_NODES, Value::string("")), 0, "node limit")?;
    turn(&mut a, tuple(vec![next, variant(0, vec![])]))?;
    assert_eq!(a.scene.nodes[1].text, "new");
    Ok(())
}

#[test]
fn inspection_rewind_replay_and_resume_restore_live_list() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut a = mount(captured(), state("a", "b", 0), &dir)?;
    a.enable_tools();
    turn(&mut a, state("c", "d", 0))?;
    let live = |prefix| {
        tuple(vec![
            labels(&[(3, "live")]),
            Value::string(prefix),
            tuple(vec![Value::string("!")]),
            Value::Int(0),
        ])
    };
    turn(&mut a, live("z"))?;
    let original = ids(&a);
    a.rewind(2)?;
    assert_eq!(a.inspect()["nodes"][2]["source"], "source1");
    assert_eq!(a.scene.nodes[2].text, "ayb");
    a.debug_key("F9")?;
    assert_eq!(a.scene.nodes[2].text, "cyd");
    a.resume_live()?;
    assert_eq!(ids(&a), original);
    assert!(turn(&mut a, live("new"))?.executed_slots.is_empty());
    assert_eq!(a.scene.nodes[1].text, "newlive!");
    Ok(())
}
