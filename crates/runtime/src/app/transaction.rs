use super::*;
use glui_bytecode::{Function, Op, Site, Slot, ViewTag, abi::Subscription};

fn variant(tag: u16, fields: Vec<Value>) -> Value {
    Value::variant(tag, fields).unwrap()
}

fn text(label: &str) -> Value {
    variant(ViewTag::Text as u16, vec![Value::string(label)])
}

fn column(child: Value) -> Value {
    variant(
        ViewTag::Column as u16,
        vec![Value::sequence(vec![text("new"), child]).unwrap()],
    )
}

fn model(tag: u16, first: Value, second: Value, subscriptions: Value) -> Value {
    variant(tag, vec![first, second, subscriptions])
}

fn none() -> Value {
    variant(0, vec![])
}

fn app(dir: &tempfile::TempDir) -> Result<App> {
    let mut package = window::tests::editor_package();
    // Messages are (next model, command). Each evaluation can trap independently.
    let functions = &mut package.program.functions;
    functions[1].code = vec![Op::Return(1)];
    let field = |index, reason: &str| {
        vec![
            Op::SwitchTag(0, vec![(index + 1, 3)], Some(1)),
            Op::Field(0, 0, index),
            Op::Return(0),
            Op::Panic(reason.into()),
        ]
    };
    functions[2].code = field(2, "subscriptions trap");
    for (slot, reason) in ["early trap", "late trap"].into_iter().enumerate() {
        package.program.slots.push(Slot {
            function: functions.len() as u16,
            reads: None,
            inputs: vec![],
            kind: SlotKind::Binding,
        });
        functions.push(Function {
            name: reason.into(),
            arity: 1,
            registers: 1,
            code: field(slot as u16, reason),
            locations: vec![],
        });
        package.template.sites.push(Site {
            parent: Some(0),
            content: Content::Fragment {
                slot,
                shape: FragmentShape::Node,
            },
        });
    }
    functions.push(Function {
        name: "renderer".into(),
        arity: 0,
        registers: 1,
        code: vec![Op::Panic("row trap".into())],
        locations: vec![],
    });
    functions.push(Function {
        name: "closure".into(),
        arity: 0,
        registers: 1,
        code: vec![Op::Closure(0, 6, vec![]), Op::Return(0)],
        locations: vec![],
    });
    functions.push(Function {
        name: "capture".into(),
        arity: 1,
        registers: 1,
        code: vec![Op::Closure(0, 3, vec![0]), Op::Return(0)],
        locations: vec![],
    });
    let open = variant(Subscription::Open as u16, vec![Value::string("still live")]);
    let initial = model(0, text("first"), text("second"), open);
    let effects = Effects::at(&package.namespace, dir.path())?;
    let mut app = App::new(package, Some(initial), 1, effects, "main", None)?;
    let timer = variant(6, vec![Value::Int(60000), Value::string("pending")]);
    app.effects.submit_prepared(app.effects.prepare(&timer)?);
    app.painter.set_profile(FrameProfile::enabled());
    Ok(app)
}

#[test]
fn rejected_turns_leave_no_scene_work_or_profile_behind() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = app(&dir)?;
    let file = app.attach_trace()?;
    app.enable_tools();
    let prior = app.model.clone();
    let ids = app.scene.index.clone();
    let state = |app: &App| {
        (
            app.next_id,
            app.scene_revision,
            app.scene.bytes,
            app.effects.deadline(),
        )
    };
    let before = state(&app);
    assert!(before.3.is_some());
    let callback = app.vm.call(7, &[])?;
    let row = variant(0, vec![Value::Int(1), callback.clone()]);
    let keyed = variant(ViewTag::Keyed as u16, vec![Value::sequence(vec![row])?]);
    let source = variant(
        Subscription::Sse as u16,
        vec![Value::string("feed"), none(), callback],
    );
    let duplicate = variant(
        Subscription::Batch as u16,
        vec![Value::sequence(vec![source.clone(), source])?],
    );
    let invalid = variant(999, vec![]);
    let window = variant(17, vec![Value::string("title"), Value::string("rejected")]);
    let render = app.vm.call(8, &[&text("row")])?;
    let row = variant(0, vec![Value::Int(2), render]);
    let valid_keyed = variant(ViewTag::Keyed as u16, vec![Value::sequence(vec![row])?]);
    let changed = || column(text("child"));
    for (next, command, reason) in [
        (
            model(1, changed(), text("ok"), none()),
            none(),
            "early trap",
        ),
        (model(2, changed(), text("ok"), none()), none(), "late trap"),
        (
            model(2, invalid.clone(), text("ok"), none()),
            none(),
            "late trap",
        ),
        (
            model(3, invalid.clone(), text("ok"), none()),
            none(),
            "subscriptions trap",
        ),
        (
            model(0, changed(), column(invalid.clone()), none()),
            none(),
            "invalid UI constructor",
        ),
        (model(0, changed(), keyed, none()), none(), "row trap"),
        (
            model(0, changed(), text("ok"), none()),
            invalid.clone(),
            "invalid Effect",
        ),
        (
            model(0, valid_keyed, text("ok"), invalid),
            window.clone(),
            "invalid Subscription",
        ),
        (
            model(0, changed(), text("ok"), duplicate),
            window,
            "duplicate SSE",
        ),
    ] {
        app.vm.begin();
        let error = app.update(variant(0, vec![next, command])).unwrap_err();
        assert!(format!("{error:#}").contains(reason), "{reason}: {error:#}");
        assert!(app.vm.same(&prior, &app.model)?);
        assert_eq!(state(&app), before);
        assert_eq!(app.scene.index, ids);
        assert_eq!(app.scene.nodes[1].text, "first");
        assert_eq!(app.scene.nodes[2].text, "second");
        assert_eq!(app.effects.take_window(), None);
        assert_eq!(
            app.effects.event(&mut app.vm, "open", "")?[0].text()?,
            "still live"
        );
        assert!(app.pending.is_empty() && app.evaluated.is_empty());
        let profile = app.painter.profile().take();
        assert_eq!(profile.us(Stage::Update), 0);
        assert_eq!(profile.rows_created, 0);
    }
    assert!(app.rewind(1).is_err());
    let next = model(0, changed(), text("done"), none());
    app.update(variant(0, vec![next, none()]))?;
    assert_eq!(app.scene_revision, before.1 + 1);
    assert_eq!(app.scene.nodes.last().unwrap().text, "done");
    assert!(app.scene.index.contains_key(&before.0));
    assert_eq!(std::fs::read_to_string(file.path())?.lines().count(), 1);
    Ok(())
}

#[test]
fn failed_mount_and_replay_keep_the_original_tree_and_targets() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = app(&dir)?;
    let live = app.model.clone();
    let state = |app: &App| {
        (
            app.scene.nodes.as_ptr(),
            app.targets.as_ptr(),
            app.next_id,
            app.scene_revision,
            app.scene.bytes,
            app.focused,
        )
    };
    app.focused = Some(app.scene.nodes[1].id);
    let before = state(&app);
    let bad = model(0, column(text("new")), Value::Int(1), none());
    assert!(
        app.mount(&app.template.clone(), bad.clone(), Mount::Startup(None))
            .is_err()
    );
    assert_eq!(state(&app), before);
    // Inject a history frame that can no longer be rendered.
    app.enable_tools();
    app.model = bad;
    app.record("invalid".into(), Duration::ZERO);
    app.model = live.clone();
    app.record("live".into(), Duration::ZERO);
    assert!(app.rewind(1).is_err());
    assert!(!app.tools.paused());
    assert_eq!(state(&app), before);
    assert!(app.vm.same(&live, &app.model)?);
    app.rewind(2)?;
    let paused = state(&app);
    assert!(app.debug_key("F9").is_err());
    assert_eq!(state(&app), paused);
    app.resume_live()?;
    assert_eq!(app.scene.nodes.as_ptr(), before.0);
    assert_eq!(app.targets.as_ptr(), before.1);
    assert_eq!(app.focused, before.5);
    assert!(app.vm.same(&live, &app.model)?);
    Ok(())
}
