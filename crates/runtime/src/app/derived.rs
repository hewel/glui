use super::*;
use glui_bytecode::{
    Function, Op, Site, Slot,
    SlotKind::{Binding, Derived},
};

#[test]
fn retained_roots_skip_inactive_slots_and_share_param_allocations() -> Result<()> {
    let shared = Value::string("shared".repeat(100));
    let limit = shared.retained_bytes(usize::MAX, 10).unwrap();
    let deps = Dependencies {
        candidates: vec![None, None, Some(shared.clone())],
        derived_slots: vec![(0, 0), (1, 1), (2, 2)],
        staged: branch::Staged::new(3),
        derived_limit: Some(limit),
        ..Default::default()
    };
    let mut scene = Scene {
        derived: vec![Some(shared.clone()), None, Some(Value::string("old"))],
        scopes: vec![
            Some(ScopeState::default()),
            None,
            Some(ScopeState {
                params: vec![shared],
                ..Default::default()
            }),
        ],
        ..Default::default()
    };
    deps.check_retained(&scene)?;
    scene.scopes[2]
        .as_mut()
        .unwrap()
        .params
        .push(Value::string("extra"));
    assert!(deps.check_retained(&scene).is_err());
    scene.scopes[2] = None;
    deps.check_retained(&scene)
}

fn package() -> Package {
    let mut p = window::tests::editor_package();
    p.program.model_schema = "derived-test".into();
    p.program.effects = false;
    p.program.subscriptions = None;
    p.program.functions[0].code = vec![Op::Text(0, "initial".into()), Op::Return(0)];
    p.program.functions[1].code = vec![Op::Return(1)];
    p
}

fn slot(p: &mut Package, kind: SlotKind, reads: Option<Vec<u16>>, inputs: &[usize], code: Vec<Op>) {
    let index = p.program.slots.len();
    p.program.slots.push(Slot {
        function: p.program.functions.len() as u16,
        reads,
        owner: 0,
        inputs: inputs
            .iter()
            .copied()
            .map(glui_bytecode::SlotInput::Derived)
            .collect(),
        kind,
    });
    p.program.functions.push(Function {
        name: format!("slot{index}"),
        arity: 1 + inputs.len() as u16,
        registers: 4,
        code,
        locations: vec![],
    });
    if kind == Binding {
        p.template.subs[0].sites.push(Site {
            parent: Some(0),
            content: Content::Element {
                kind: Kind::Text,
                style: 0,
                text: String::new(),
                placeholder: String::new(),
                binding: Some(index),
                click: None,
                input: None,
            },
            modifiers: vec![],
        });
    }
}

fn app(p: Package, model: Value, dir: &tempfile::TempDir) -> Result<App> {
    let effects = Effects::at(&p.namespace, dir.path())?;
    App::new(p, Some(model), 1, effects, "main", None)
}

fn turn(app: &mut App, model: Value) -> Result<trace::Turn> {
    app.vm.begin();
    let mut trace = trace::Turn::default();
    app.update_inner(model, &mut trace)?;
    assert_eq!(trace.scheduled_slots, trace.executed_slots);
    Ok(trace)
}

fn model(label: &str, direct: &str, unrelated: i64) -> Value {
    Value::variant(
        0,
        vec![
            Value::string(label),
            Value::string(direct),
            Value::Int(unrelated),
        ],
    )
    .unwrap()
}

fn projection(p: &mut Package) {
    slot(
        p,
        Derived,
        Some(vec![0, 1]),
        &[],
        vec![Op::Field(0, 0, 0), Op::Return(0)],
    );
}

#[test]
fn fanout_cutoff_preserves_direct_subscribers_and_old_identity() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = package();
    projection(&mut p);
    for _ in 0..2 {
        slot(&mut p, Binding, Some(vec![]), &[0], vec![Op::Return(1)]);
    }
    slot(
        &mut p,
        Binding,
        Some(vec![1]),
        &[0],
        vec![Op::Field(0, 0, 1), Op::Concat(0, 0, 1), Op::Return(0)],
    );
    let mut a = app(p, model("a", "x", 0), &dir)?;
    assert_eq!(a.scene.nodes[3].text, "xa");
    let changed = turn(&mut a, model("b", "y", 0))?;
    assert_eq!(changed.scheduled_derived, [0]);
    assert_eq!(changed.executed_slots, [0, 1, 2, 3]);
    assert_eq!(a.scene.nodes[1].text, "b");
    assert_eq!(a.scene.nodes[2].text, "b");
    assert_eq!(a.scene.nodes[3].text, "yb");
    assert!(turn(&mut a, model("b", "y", 1))?.executed_slots.is_empty());
    let old = a.scene.derived[0].clone();
    let cutoff = turn(&mut a, model("b", "z", 1))?;
    assert_eq!(cutoff.derived_equal_cutoffs, 1);
    assert_eq!(cutoff.executed_slots, [0, 3]);
    assert_eq!(a.scene.nodes[3].text, "zb");
    assert!(
        matches!((&old, &a.scene.derived[0]), (Some(Value::Text(x)), Some(Value::Text(y))) if Rc::ptr_eq(x, y))
    );
    Ok(())
}

#[test]
fn comparison_exhaustion_propagates_to_consumers() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = package();
    projection(&mut p);
    slot(&mut p, Binding, Some(vec![]), &[0], vec![Op::Return(1)]);
    let text = "x".repeat(REUSE_WORK + 1);
    let mut a = app(p, model(&text, "a", 0), &dir)?;
    let trace = turn(&mut a, model(&text, "b", 0))?;
    assert_eq!(trace.executed_slots, [0, 1]);
    assert_eq!(trace.derived_comparison_unknown, 1);
    assert_eq!(trace.derived_equal_cutoffs, 0);
    Ok(())
}

#[test]
fn chain_stops_at_cutoff_and_joins_staged_and_committed_inputs_in_parameter_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = package();
    projection(&mut p);
    slot(
        &mut p,
        Derived,
        Some(vec![]),
        &[0],
        vec![Op::Concat(0, 1, 1), Op::Return(0)],
    );
    slot(&mut p, Binding, Some(vec![]), &[1], vec![Op::Return(1)]);
    slot(
        &mut p,
        Derived,
        Some(vec![2]),
        &[],
        vec![Op::Field(0, 0, 2), Op::Return(0)],
    );
    slot(
        &mut p,
        Binding,
        Some(vec![]),
        &[3, 1],
        vec![Op::Concat(0, 1, 2), Op::Return(0)],
    );
    let state = |s, d, t| {
        Value::variant(0, vec![Value::string(s), Value::Int(d), Value::string(t)]).unwrap()
    };
    let mut a = app(p, state("a", 0, "!"), &dir)?;
    assert_eq!(a.scene.nodes[2].text, "!aa");
    assert_eq!(turn(&mut a, state("a", 1, "!"))?.executed_slots, [0]);
    let trace = turn(&mut a, state("b", 1, "!"))?;
    assert_eq!(trace.scheduled_derived, [0, 1]);
    assert_eq!(trace.executed_slots, [0, 1, 2, 4]);
    assert_eq!(a.scene.nodes[1].text, "bb");
    assert_eq!(a.scene.nodes[2].text, "!bb");
    assert_eq!(turn(&mut a, state("b", 1, "?"))?.executed_slots, [3, 4]);
    assert_eq!(a.scene.nodes[2].text, "?bb");
    Ok(())
}

fn trap(reason: &str) -> Vec<Op> {
    vec![
        Op::SwitchTag(0, vec![(1, 3)], Some(1)),
        Op::Field(0, 0, 0),
        Op::Return(0),
        Op::Panic(reason.into()),
    ]
}

#[test]
fn interleaved_binding_traps_before_derived_on_mount_and_update() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = package();
    slot(&mut p, Binding, None, &[], trap("first binding"));
    slot(&mut p, Derived, None, &[], trap("later derived"));
    slot(&mut p, Binding, Some(vec![]), &[1], vec![Op::Return(1)]);
    let mut a = app(p, model("a", "", 0), &dir)?;
    let bad = Value::variant(1, vec![])?;
    let template = a.template.clone();
    for error in [
        a.mount(&template, bad.clone(), Mount::Replay).unwrap_err(),
        a.update(bad).unwrap_err(),
    ] {
        assert!(format!("{error:#}").contains("first binding"));
    }
    Ok(())
}

#[test]
fn failed_evaluation_materialization_and_prepare_discard_derived_replacements() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = package();
    p.program.effects = true;
    slot(
        &mut p,
        Derived,
        None,
        &[],
        vec![Op::Field(0, 0, 0), Op::Return(0)],
    );
    slot(
        &mut p,
        Binding,
        Some(vec![]),
        &[0],
        vec![
            Op::SwitchTag(0, vec![(1, 2)], Some(1)),
            Op::Return(1),
            Op::Panic("binding trap".into()),
        ],
    );
    let mut a = app(p, model("old", "", 0), &dir)?;
    let msg = |tag, v, command| {
        Value::variant(
            0,
            vec![
                Value::variant(tag, vec![v]).unwrap(),
                Value::variant(command, vec![]).unwrap(),
            ],
        )
        .unwrap()
    };
    for rejected in [
        msg(1, Value::string("new"), 0),
        msg(0, Value::Int(123), 0),
        msg(0, Value::string("new"), 999),
    ] {
        assert!(a.update(rejected).is_err());
        assert_eq!(a.scene.derived[0].as_ref().unwrap().text()?, "old");
        assert_eq!(a.model.field(0)?.text()?, "old");
        assert_eq!(a.scene.nodes[1].text, "old");
        assert!(a.deps.candidates.iter().all(Option::is_none));
    }
    assert_eq!(
        turn(&mut a, msg(0, Value::string("new"), 0))?.executed_slots,
        [0, 1]
    );
    assert_eq!(a.scene.nodes[1].text, "new");
    Ok(())
}

#[test]
fn retained_cap_counts_unchanged_roots_but_not_shared_or_replaced_allocations() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = package();
    for field in 0..2 {
        slot(
            &mut p,
            Derived,
            Some(vec![field]),
            &[],
            vec![Op::Field(0, 0, field), Op::Return(0)],
        );
    }
    let shared = Value::string("a".repeat(512));
    let limit = shared.retained_bytes(1024, 1).unwrap();
    let initial = Value::variant(0, vec![shared.clone(), shared])?;
    let mut a = app(p, initial.clone(), &dir)?;
    a.deps.derived_limit = Some(limit);
    let template = a.template.clone();
    a.mount(&template, initial, Mount::Startup(None))?;
    let oversized = model(&"b".repeat(512), &"a".repeat(512), 0);
    for err in [
        a.update(oversized.clone()).unwrap_err(),
        a.mount(&template, oversized, Mount::Replay).unwrap_err(),
        a.update(model(&"c".repeat(1024), "a", 0)).unwrap_err(),
    ] {
        assert!(err.to_string().contains("derived retained"));
        assert_eq!(
            a.scene.derived[0].as_ref().unwrap().text()?,
            "a".repeat(512)
        );
        assert!(!a.tools.paused());
    }
    a.update(model("ok", "small", 0))?;
    assert_eq!(a.scene.derived[0].as_ref().unwrap().text()?, "ok");
    Ok(())
}

#[test]
fn replay_reload_and_secondary_windows_isolate_captured_closures() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = package();
    slot(
        &mut p,
        Derived,
        None,
        &[],
        vec![Op::Closure(1, 3, vec![0]), Op::Return(1)],
    );
    slot(
        &mut p,
        Binding,
        Some(vec![]),
        &[0],
        vec![Op::Apply(0, 1, vec![]), Op::Return(0)],
    );
    let mut a = app(p.clone(), Value::string("first"), &dir)?;
    let closure = |app: &App| match &app.scene.derived[0] {
        Some(Value::Closure(c)) => c.clone(),
        _ => panic!("expected derived closure"),
    };
    a.enable_tools();
    a.update(Value::string("second"))?;
    a.update(Value::string("live"))?;
    let live = closure(&a);
    a.rewind(1)?;
    assert_eq!(a.scene.nodes[1].text, "second");
    assert!(!Rc::ptr_eq(&closure(&a), &live));
    a.rewind(1)?;
    assert_eq!(a.scene.nodes[1].text, "first");
    a.resume_live()?;
    assert!(Rc::ptr_eq(&closure(&a), &live));
    assert_eq!(a.scene.nodes[1].text, "live");
    p.program.functions[3].code = vec![Op::Concat(0, 0, 0), Op::Return(0)];
    a.reload(p)?;
    assert!(!Rc::ptr_eq(&closure(&a), &live));
    assert_eq!(a.scene.nodes[1].text, "livelive");
    let (mut child, ()) = a.secondary("child", |_| Ok(()))?;
    assert!(!Rc::ptr_eq(&closure(&a), &closure(&child)));
    assert_eq!(child.scene.nodes[1].text, "initialinitial");
    child.update(Value::string("child"))?;
    assert_eq!(child.scene.nodes[1].text, "childchild");
    assert_eq!(a.scene.nodes[1].text, "livelive");
    Ok(())
}
