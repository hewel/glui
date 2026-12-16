use super::*;
use glui_bytecode::{
    AttrSource, Function, HandlerSource, Modifier, Op, Site, Slot, ViewTag,
    abi::{Attribute, Subscription, TUPLE},
};

#[test]
fn visual_replacement_only_transfers_compatible_session_data() -> Result<()> {
    use input::surface_fixture::{Probe, surface_package};
    let dir = tempfile::tempdir()?;
    let probe = Probe::default();
    probe.0.lock().unwrap().version = Some(1);
    let mut hosts = crate::HostRegistry::default();
    hosts.register_surface("panel", probe.clone()).unwrap();
    let mut p = surface_package();
    p.program.model_schema = "same".into();
    let effects = Effects::at(&p.namespace, dir.path())?.with_hosts(hosts);
    let mut app = App::new(p.clone(), None, 1, effects, "main", None)?;
    while app.effects.take_window().is_some() {}
    let generation = app.surface_status("panel", "unsaved").unwrap().generation;
    probe.0.lock().unwrap().commits.push("saved".into());
    let mut bad = p.clone();
    bad.permissions.clear();
    assert!(app.reload(bad).is_err());
    assert_eq!(
        app.surface_status("panel", "unsaved").unwrap().generation,
        generation
    );
    assert_eq!(probe.0.lock().unwrap().unmounts, 0);
    app.reload(p.clone())?;
    assert!(app.surface_status("panel", "unsaved").unwrap().generation > generation);
    assert_eq!(
        probe.0.lock().unwrap().restored,
        [None, Some("saved".into())]
    );
    probe.0.lock().unwrap().version = Some(2);
    app.reload(p.clone())?;
    p.program.model_schema = "different".into();
    app.reload(p.clone())?;
    assert_eq!(probe.0.lock().unwrap().restored[2..], [None, None]);
    app.effects.set_host_policy(Some(Default::default()));
    assert!(app.surface_status("panel", "unsaved").is_none());
    app.effects.set_host_policy(None);
    app.reload(p)?;
    assert!(probe.0.lock().unwrap().restored.last().unwrap().is_none());
    Ok(())
}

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

fn fixed(key: &str, value: usize) -> Modifier {
    Modifier::Attr(AttrSource::Fixed {
        key: key.into(),
        value,
    })
}

fn attr(key: &str, value: &str) -> Value {
    variant(
        Attribute::Attribute as u16,
        vec![Value::string(key), Value::string(value)],
    )
}

fn element(parent: usize, kind: Kind, modifiers: Vec<Modifier>) -> Site {
    Site {
        parent: Some(parent),
        content: Content::Element {
            kind,
            style: 0,
            text: "initial".into(),
            placeholder: String::new(),
            binding: None,
            input: None,
            click: None,
        },
        modifiers,
    }
}

fn modifier_app(dir: &tempfile::TempDir, sites: Vec<Site>, fields: Vec<Value>) -> Result<App> {
    let mut package = input::editor_package();
    package.program.subscriptions = None;
    package.template.subs[0].sites.extend(sites);
    for field in 0..fields.len() as u16 {
        package.program.slots.push(Slot {
            function: package.program.functions.len() as u16,
            reads: Some(vec![field]),
            owner: 0,
            inputs: vec![],
            kind: SlotKind::Binding,
        });
        package.program.functions.push(Function {
            name: format!("field{field}"),
            arity: 1,
            registers: 1,
            code: vec![Op::Field(0, 0, field), Op::Return(0)],
            locations: vec![],
        });
    }
    let effects = Effects::at(&package.namespace, dir.path())?;
    App::new(package, Some(variant(0, fields)), 1, effects, "main", None)
}

#[test]
fn dynamic_styles_publish_only_effective_changes_and_rollback_invalid_layers() -> Result<()> {
    use glui_bytecode::{StyleSource, Utility};
    let dir = tempfile::tempdir()?;
    let layer = |color| {
        Value::sequence(vec![variant(
            Utility::Token as u16,
            vec![Value::string("accent"), Value::Int(color)],
        )])
    };
    let site = element(
        0,
        Kind::Text,
        vec![
            Modifier::Style(StyleSource::Dynamic(0)),
            Modifier::Style(StyleSource::Dynamic(1)),
        ],
    );
    let empty = Value::sequence(vec![])?;
    let mut app = modifier_app(&dir, vec![site], vec![layer(1)?, layer(2)?])?;
    let id = app.scene.nodes[1].id;
    let prepare = |app: &mut App| app.painter.prepare(&app.scene, app.size, 1.);
    prepare(&mut app);
    let runs = app.painter.layout_runs;
    let profile = FrameProfile::enabled();
    app.painter.set_profile(profile.clone());
    app.update(variant(0, vec![layer(3)?, layer(2)?]))?;
    prepare(&mut app);
    assert_eq!(profile.take().nodes_styled, 0);
    assert!(
        app.update(variant(0, vec![layer(4)?, Value::Int(0)]))
            .is_err()
    );
    app.update(variant(0, vec![layer(3)?, empty.clone()]))?;
    prepare(&mut app);
    assert_eq!(profile.take().nodes_styled, 1);
    let resolved = app
        .scene
        .node(id)
        .unwrap()
        .style
        .resolve(None, 0, 640., false);
    assert_eq!(
        resolved.palette.color("accent"),
        Some(style::rgba(0x000003ff))
    );
    app.update(variant(0, vec![empty.clone(), empty]))?;
    prepare(&mut app);
    assert_eq!(app.painter.layout_runs, runs);
    assert_eq!(app.scene.bytes, fragment::retained_size(&app.scene.nodes));
    Ok(())
}

#[test]
fn modifier_cache_is_atomic_across_rejection_and_playback() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut site = element(
        0,
        Kind::Text,
        vec![
            Modifier::Attr(AttrSource::Dynamic(0)),
            fixed("spans", 1),
            fixed("a11y_live", 2),
            Modifier::Attr(AttrSource::Static {
                key: "a11y_live".into(),
                value: "off".into(),
            }),
            fixed("label", 4),
        ],
    );
    let Content::Element { binding, .. } = &mut site.content else {
        unreachable!()
    };
    *binding = Some(3);
    let fields = |key, spans, live, text, label| {
        vec![
            attr(key, "true"),
            Value::string(spans),
            Value::string(live),
            Value::string(text),
            Value::string(label),
        ]
    };
    let mut app = modifier_app(
        &dir,
        vec![site],
        fields("disabled", "v1;1", "off", "a", "first"),
    )?;
    let id = app.scene.nodes[1].id;
    app.enable_tools();
    let update = |app: &mut App, fields| app.update(variant(0, fields));
    update(
        &mut app,
        fields("selected", "v1;3", "polite", "abc", "second"),
    )?;
    let node = app.scene.node(id).unwrap();
    assert!(node.attrs.selected && !node.attrs.disabled);
    assert_eq!((&*node.text, &*node.attrs.spans), ("abc", "v1;3"));
    assert_eq!(app.scene.bytes, fragment::retained_size(&app.scene.nodes));
    for (spans, live, reason) in [
        ("v1;1", "bad", "invalid a11y_live"),
        ("v1;3", "polite", "invalid span boundary"),
    ] {
        let err = update(&mut app, fields("disabled", spans, live, "a", "rejected")).unwrap_err();
        assert!(err.to_string().contains(reason), "{err}");
        assert_eq!(app.scene.node(id).unwrap().attrs.label, "second");
    }
    update(
        &mut app,
        fields("selected", "v1;3", "polite", "abc", "live"),
    )?;
    assert!(app.scene.node(id).unwrap().attrs.selected);
    app.rewind(1)?;
    app.rewind(1)?;
    assert!(app.scene.nodes[1].attrs.disabled);
    app.resume_live()?;
    update(
        &mut app,
        fields("selected", "v1;3", "polite", "abc", "after"),
    )?;
    let node = app.scene.node(id).unwrap();
    assert!(node.attrs.selected && !node.attrs.disabled);
    assert_eq!(node.attrs.spans, "v1;3");
    Ok(())
}

#[test]
fn modifier_changes_refresh_interaction_anchors_and_accessibility() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let callback = Vm::new(input::editor_package().program)?
        .call(2, &[&Value::Int(0)])?
        .field(1)?
        .clone();
    let mut input = element(1, Kind::Input, vec![]);
    let Content::Element {
        input: change,
        click,
        ..
    } = &mut input.content
    else {
        unreachable!()
    };
    *change = Some(4);
    *click = Some(5);
    let sites = vec![
        element(0, Kind::Column, vec![fixed("disabled", 0)]),
        input,
        element(
            0,
            Kind::Text,
            vec![
                fixed("modal", 1),
                fixed("prevent_close", 6),
                fixed("a11y_live", 2),
                Modifier::Attr(AttrSource::Dynamic(3)),
            ],
        ),
    ];
    let fields = |disabled, modal, live, placement| {
        vec![
            Value::string(disabled),
            Value::string(modal),
            Value::string(live),
            placement,
            callback.clone(),
            none(),
            Value::string(modal),
        ]
    };
    let mut app = modifier_app(
        &dir,
        sites,
        fields("false", "false", "off", attr("label", "notice")),
    )?;
    let input = app.scene.nodes[2].id;
    let popup = app.scene.nodes[3].id;
    let prepare = |app: &mut App| app.painter.prepare(&app.scene, app.size, 1.);
    prepare(&mut app);
    for (disabled, modal) in [("true", "false"), ("false", "true")] {
        app.focused = Some(input);
        app.hovered = Some(input);
        app.pressed = Some(input);
        app.painter.set_preedit(input, "ime".into(), None);
        app.update(variant(
            0,
            fields(disabled, modal, "assertive", attr("label", "notice")),
        ))?;
        prepare(&mut app);
        assert!(app.scene.blocked(input));
        assert_eq!((app.focused, app.hovered, app.pressed), (None, None, None));
        assert!(!app.painter.is_composing());
        assert_eq!(app.scene.prevent_close(), modal == "true");
        assert_eq!(app.scene.modal, (modal == "true").then_some(3));
        assert!(
            access::snapshot(&app)
                .nodes
                .iter()
                .any(|(id, n)| id.0 == popup && n.live() == Some(accesskit::Live::Assertive))
        );
        app.update(variant(
            0,
            fields("false", "false", "off", attr("label", "notice")),
        ))?;
        prepare(&mut app);
        assert!(!app.scene.blocked(input));
    }
    for (target, hidden) in [("id:missing", true), ("parent", false)] {
        let anchor = format!("bottom,start,8,8,true,true,{target}");
        app.update(variant(
            0,
            fields("false", "false", "off", attr("anchor", &anchor)),
        ))?;
        prepare(&mut app);
        assert!(app.scene.has_anchors);
        assert_eq!(app.painter.is_overlay_hidden(popup), hidden);
    }
    app.update(variant(
        0,
        fields("false", "false", "off", attr("label", "restored")),
    ))?;
    prepare(&mut app);
    assert!(!app.scene.has_anchors);
    assert_eq!(app.scene.node(popup).unwrap().attrs.label, "restored");
    Ok(())
}

#[test]
fn button_validates_dynamic_handler_and_disabled_together() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut vm = Vm::new(input::editor_package().program)?;
    let mut fields = |name, capture, disabled| -> Result<_> {
        let cb = vm.call(2, &[&Value::Int(0)])?.field(1)?.clone();
        Ok(vec![
            variant(TUPLE, vec![Value::string(name), Value::Bool(capture), cb]),
            Value::string(disabled),
        ])
    };
    let site = element(
        0,
        Kind::Button,
        vec![
            Modifier::Handler(HandlerSource::Dynamic(0)),
            fixed("disabled", 1),
        ],
    );
    let mut app = modifier_app(&dir, vec![site], fields("click", false, "false")?)?;
    let id = app.scene.nodes[1].id;
    app.painter.prepare(&app.scene, app.size, 1.);
    app.painter.set_profile(FrameProfile::enabled());
    app.update(variant(0, fields("click", false, "false")?))?;
    app.painter.prepare(&app.scene, app.size, 1.);
    app.painter
        .profile()
        .count(|c| assert_eq!(c.nodes_styled, 0));
    assert!(
        app.update(variant(0, fields("other", true, "false")?))
            .is_err()
    );
    app.update(variant(0, fields("other", true, "true")?))?;
    let node = app.scene.node(id).unwrap();
    assert!(node.attrs.disabled && node.attrs.handlers[0].capture);
    assert_eq!(node.attrs.handlers[0].name, "other");
    Ok(())
}

fn app(dir: &tempfile::TempDir) -> Result<App> {
    let mut package = input::editor_package();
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
            owner: 0,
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
        package.template.subs[0].sites.push(Site {
            parent: Some(0),
            modifiers: vec![],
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
        app.assert_scratch_clear();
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
    let live_scopes = app.scene.scopes.as_ptr();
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
    assert_ne!(app.scene.scopes.as_ptr(), live_scopes);
    assert_eq!(app.targets.as_ptr(), before.1);
    assert!(app.debug_key("F9").is_err());
    assert_eq!(state(&app), paused);
    app.resume_live()?;
    assert_eq!(app.scene.nodes.as_ptr(), before.0);
    assert_eq!(app.scene.scopes.as_ptr(), live_scopes);
    assert_eq!(app.targets.as_ptr(), before.1);
    assert_eq!(app.focused, before.5);
    assert!(app.vm.same(&live, &app.model)?);
    Ok(())
}
