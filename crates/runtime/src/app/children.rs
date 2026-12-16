use super::*;
use glui_bytecode::{
    FragmentShape::{Children, Node as Single},
    Function, Op, Site, Slot, ViewTag,
};
use input::Input;
use serde_json::json;

fn variant(tag: u16, fields: Vec<Value>) -> Value {
    Value::variant(tag, fields).unwrap()
}

fn list(items: Vec<Value>) -> Value {
    Value::sequence(items).unwrap()
}

fn text(s: &str) -> Value {
    variant(ViewTag::Text as u16, vec![Value::string(s)])
}

fn attr(node: Value, key: &str, value: &str) -> Value {
    let pair = variant(0, vec![Value::string(key), Value::string(value)]);
    variant(ViewTag::Decorated as u16, vec![node, pair])
}

fn package(shapes: &[FragmentShape]) -> Package {
    let mut package = input::editor_package();
    let program = &mut package.program;
    program.model_schema = "fields".into();
    program.subscriptions = None;
    // Messages supply the transition, including the effect to prepare.
    program.functions[1].code = vec![Op::Return(1)];
    program.functions[2].code = vec![Op::Closure(0, 3, vec![0]), Op::Return(0)];
    for (slot, &shape) in shapes.iter().enumerate() {
        program.slots.push(Slot {
            function: program.functions.len() as u16,
            reads: None,
            owner: 0,
            inputs: vec![],
            kind: SlotKind::Binding,
        });
        program.functions.push(Function {
            name: format!("field{slot}"),
            arity: 1,
            registers: 1,
            code: vec![Op::Field(0, 0, slot as u16), Op::Return(0)],
            locations: vec![(0, format!("source{slot}"))],
        });
        package.template.subs[0].sites.push(Site {
            parent: Some(0),
            modifiers: vec![],
            content: Content::Fragment { slot, shape },
        });
    }
    package
}

fn mount(dir: &tempfile::TempDir, package: Package, fields: Vec<Value>) -> Result<App> {
    let effects = Effects::at(&package.namespace, dir.path())?;
    App::new(
        package,
        Some(variant(0, fields)),
        1,
        effects,
        "children",
        None,
    )
}

fn transition(fields: Vec<Value>, effect: u16) -> Value {
    variant(0, vec![variant(0, fields), variant(effect, vec![])])
}

fn update(app: &mut App, fields: Vec<Value>) -> Result<()> {
    app.vm.begin();
    app.update(transition(fields, 0))?;
    assert_eq!(app.scene.bytes, fragment::retained_size(&app.scene.nodes));
    Ok(())
}

fn check(app: &App, labels: &[&str], offsets: &[usize]) {
    let scene = &app.scene;
    assert_eq!(scene.scope(0).offsets, offsets);
    assert_eq!(scene.nodes.len(), labels.len() + 1);
    assert_eq!(scene.index.len(), scene.nodes.len());
    assert_eq!(scene.bytes, fragment::retained_size(&scene.nodes));
    for (i, node) in scene.nodes.iter().enumerate() {
        assert_eq!(scene.index[&node.id], i);
        assert_eq!(node.parent, (i != 0).then_some(0));
        if i != 0 {
            assert_eq!(node.text, labels[i - 1]);
        }
    }
}

#[test]
fn nested_scopes_shift_ancestor_sentinels_and_later_arms() -> Result<()> {
    use glui_bytecode::SubTemplate;
    let dir = tempfile::tempdir()?;
    let mut app = mount(
        &dir,
        package(&[Single, Single, Single, Single]),
        vec![text("one"), text("two"), text("three"), text("four")],
    )?;
    // Exercise metadata independently of runtime support for branch evaluation.
    let mut template = (*app.template).clone();
    let branch = |arm| Site {
        parent: Some(0),
        modifiers: vec![],
        content: Content::Branch {
            selector: 0,
            shape: Children,
            arms: vec![arm],
        },
    };
    let container = template.subs[0].sites[0].clone();
    let mut leaf = container.clone();
    leaf.parent = Some(2);
    if let Content::Element { kind, .. } = &mut leaf.content {
        *kind = Kind::Text;
    }
    template.subs[0].sites = vec![container.clone(), branch(1), branch(2)];
    let empty = Site {
        parent: None,
        modifiers: vec![],
        content: Content::Fragment {
            slot: 0,
            shape: Children,
        },
    };
    template.subs.push(SubTemplate {
        params: 0,
        sites: vec![container.clone(), branch(3)],
    });
    template.subs.push(SubTemplate {
        params: 0,
        sites: vec![empty.clone()],
    });
    template.subs.push(SubTemplate {
        params: 0,
        sites: vec![empty.clone(), empty, container, leaf],
    });
    let layout = CompiledScope::compile(&template);
    let state = |offsets: &[usize], selected: &[(usize, usize)]| {
        Some(ScopeState {
            offsets: offsets.to_vec(),
            selected: selected.iter().copied().collect(),
            ..Default::default()
        })
    };
    let scene = &mut app.scene;
    scene.scopes = vec![
        state(&[0, 1, 4, 5], &[(1, 1), (2, 2)]),
        state(&[1, 2, 4], &[(1, 3)]),
        state(&[4, 5], &[]),
        state(&[2, 2, 2, 3, 4], &[]),
    ];
    let inner = |site| SiteRef { sub: 3, site };
    assert_eq!(scene.own_range(SiteRef::root(1)), 1..1);
    assert_eq!(scene.structural_span(&layout, SiteRef::root(1)), 1..4);
    assert_eq!(scene.own_range(inner(0)), 2..2);
    assert_eq!(scene.own_range(inner(1)), 2..2);
    assert_eq!(scene.own_range(inner(2)), 2..3);
    assert_eq!(scene.structural_span(&layout, inner(2)), 2..4);
    assert_eq!(scene.own_range(inner(3)), 3..4);
    assert_eq!(scene.structural_span(&layout, inner(3)), 3..4);
    assert_eq!(scene.producer(2), inner(2));
    scene.shift_after(&layout, inner(1), 0, 3);
    assert_eq!(scene.scope(3).offsets, [2, 2, 5, 6, 7]);
    assert_eq!(scene.scope(1).offsets, [1, 2, 7]);
    assert_eq!(scene.scope(0).offsets, [0, 1, 7, 8]);
    assert_eq!(scene.scope(2).offsets, [7, 8]);
    scene.shift_after(&layout, inner(1), 3, 0);
    assert_eq!(scene.scope(2).offsets, [4, 5]);
    assert_eq!(scene.structural_span(&layout, SiteRef::root(0)), 0..5);
    let targets = [
        Target::Label(inner(3)),
        Target::Fragment(SiteRef { sub: 2, site: 0 }, Children),
        Target::Fragment(SiteRef::root(1), Children),
    ];
    let mut values = vec![(0, Value::Int(0)), (1, Value::Int(0)), (2, Value::Int(0))];
    scope::normalize(&mut values, &targets, &layout);
    assert_eq!(values.iter().map(|v| v.0).collect::<Vec<_>>(), [2, 1]);
    app.targets[0] = Target::Label(inner(2));
    assert_eq!(app.inspect()["nodes"][2]["source"], "source0");
    Ok(())
}

#[test]
fn frontier_debits_a_container_once_and_preserves_empty_siblings() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = package(&[Single, Children, Children, Children, Single]);
    let sites = &mut p.template.subs[0].sites;
    let mut container = sites[0].clone();
    container.parent = Some(0);
    sites.insert(1, container);
    sites[2].parent = Some(1);
    sites[3].parent = Some(1);
    let app = mount(
        &dir,
        p,
        vec![
            text("inside"),
            list(vec![]),
            list(vec![]),
            list(vec![]),
            text("outside"),
        ],
    )?;
    let root = SiteRef::root;
    assert_eq!(app.scene.own_range(root(1)), 1..2);
    assert_eq!(app.scene.structural_span(&app.layout, root(1)), 1..3);
    // Model a future structural replacement at the container, with its
    // descendant slots evaluated first and empty siblings at its end.
    let targets = [
        Target::Label(root(2)),
        Target::Modifier {
            site: root(2),
            index: 0,
        },
        Target::Fragment(root(3), Children),
        Target::Fragment(root(5), Children),
        Target::Fragment(root(1), Single),
        Target::Fragment(root(4), Children),
    ];
    let mut values: Vec<_> = (0..targets.len()).map(|i| (i, Value::Int(0))).collect();
    scope::normalize(&mut values, &targets, &app.layout);
    assert_eq!(values.iter().map(|v| v.0).collect::<Vec<_>>(), [4, 5, 3]);
    let mut budget = budget::Budget::unchanged(&app.scene, &app.layout, &targets, &values)?;
    assert_eq!(budget.bytes(), "outside".len());
    budget.charge_nodes(MAX_NODES - 2)?;
    assert!(budget.charge_nodes(1).is_err());
    Ok(())
}

#[test]
fn sibling_matching_consumes_incompatible_duplicates_and_gates_descendants() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let row = |name| {
        attr(
            variant(ViewTag::Row as u16, vec![list(vec![text("child")])]),
            "id",
            name,
        )
    };
    let mut app = mount(
        &dir,
        package(&[Children]),
        vec![list(vec![
            text("anonymous"),
            attr(text("first"), "id", "dup"),
            row("dup"),
            row("old"),
        ])],
    )?;
    let old: Vec<_> = app.scene.nodes.iter().map(|n| n.id).collect();
    let first_new = app.next_id;
    update(
        &mut app,
        vec![list(vec![
            text("changed"),
            row("dup"),
            row("dup"),
            row("new"),
        ])],
    )?;
    let ids: Vec<_> = app.scene.nodes.iter().map(|n| n.id).collect();
    assert_eq!(ids[1], old[1]);
    assert!(ids[2] >= first_new && ids[3] >= first_new);
    assert_eq!(ids[4..6], old[3..5]);
    assert!(ids[6] >= first_new && ids[7] >= first_new);
    Ok(())
}

#[test]
fn adjacent_empty_sites_commit_in_template_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let fields = |a, b| vec![text("prefix"), list(a), list(b), text("suffix")];
    let empty = || fields(vec![], vec![]);
    let both = || fields(vec![text("a1"), text("a2")], vec![text("b1")]);
    let mut app = mount(
        &dir,
        package(&[Single, Children, Children, Single]),
        empty(),
    )?;
    let suffix = app.scene.nodes[2].id;
    check(&app, &["prefix", "suffix"], &[0, 1, 2, 2, 2, 3]);
    assert_eq!(app.inspect()["nodes"][2]["source"], "source3");
    app.enable_tools();
    app.debug_key("F7")?;
    update(&mut app, both())?;
    check(
        &app,
        &["prefix", "a1", "a2", "b1", "suffix"],
        &[0, 1, 2, 4, 5, 6],
    );
    let a = app.scene.nodes[2].id;
    let b = app.scene.nodes[4].id;
    update(
        &mut app,
        fields(vec![text("a1"), text("a2"), text("a3")], vec![]),
    )?;
    check(
        &app,
        &["prefix", "a1", "a2", "a3", "suffix"],
        &[0, 1, 2, 5, 5, 6],
    );
    assert_eq!(app.scene.nodes[2].id, a);
    assert!(app.scene.node(b).is_none());
    assert_eq!(app.inspect()["nodes"][5]["source"], "source3");
    update(&mut app, both())?;
    app.painter.prepare(&app.scene, app.size, 1.);
    let removed = app.scene.nodes[2..5]
        .iter()
        .map(|n| n.id)
        .collect::<Vec<_>>();
    for &id in &removed {
        assert!(!app.painter.describe(id).is_empty());
    }
    update(&mut app, empty())?;
    check(&app, &["prefix", "suffix"], &[0, 1, 2, 2, 2, 3]);
    assert_eq!(app.scene.nodes[2].id, suffix);
    app.painter.prepare(&app.scene, app.size, 1.);
    for id in removed {
        assert!(app.scene.node(id).is_none());
        assert!(app.painter.describe(id).is_empty());
    }
    Ok(())
}

#[test]
fn nested_insertions_only_rebase_surviving_suffix_parents() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let row = |s| variant(ViewTag::Row as u16, vec![list(vec![text(s)])]);
    let fields = |items| vec![list(items), row("suffix")];
    let mut app = mount(&dir, package(&[Children, Single]), fields(vec![]))?;
    let suffix = app.scene.nodes[2].id;
    let overlay = attr(
        attr(row("child"), "modal", "true"),
        "anchor",
        "bottom,start,8,8,true,true,parent",
    );
    update(&mut app, fields(vec![text("first"), overlay]))?;
    assert_eq!(app.scene.scope(0).offsets, [0, 1, 4, 6]);
    assert_eq!(app.scene.nodes[2].parent, Some(0));
    assert_eq!(app.scene.nodes[3].parent, Some(2));
    assert_eq!(app.scene.node(suffix).unwrap().parent, Some(4));
    assert_eq!(app.scene.modal, Some(2));
    assert!(app.scene.has_anchors);
    update(&mut app, fields(vec![]))?;
    assert_eq!(app.scene.node(suffix).unwrap().parent, Some(1));
    assert_eq!(app.scene.modal, None);
    assert!(!app.scene.has_anchors);
    Ok(())
}

#[test]
fn named_inputs_and_retained_rows_keep_editor_state_across_moves() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut package = package(&[Single, Children, Single]);
    let callback = package.program.functions.len() as u16;
    package.program.functions.push(Function {
        name: "callback".into(),
        arity: 0,
        registers: 1,
        code: vec![Op::Closure(0, 3, vec![]), Op::Return(0)],
        locations: vec![],
    });
    let mut app = mount(
        &dir,
        package,
        vec![text("before"), list(vec![]), text("after")],
    )?;
    let change = app.vm.call(callback, &[])?;
    let editor = |s| {
        variant(
            ViewTag::Input as u16,
            vec![
                Value::string(s),
                Value::string(""),
                change.clone(),
                Value::Int(0),
            ],
        )
    };
    let fields = |items| vec![editor("before"), list(items), editor("after")];
    let named = |s| attr(editor(s), "id", "duplicate");
    let row = variant(ViewTag::Row as u16, vec![list(vec![editor("inside")])]);
    let renderer = app.vm.call(2, &[&row])?;
    let keyed = |keys: &[i64]| {
        let rows = keys
            .iter()
            .map(|&k| variant(0, vec![Value::Int(k), renderer.clone()]))
            .collect();
        attr(
            variant(ViewTag::Keyed as u16, vec![list(rows)]),
            "id",
            "rows",
        )
    };
    let initial = || fields(vec![named("first"), named("second"), keyed(&[1, 2])]);
    let moved = || {
        fields(vec![
            text("start"),
            keyed(&[3, 2, 1]),
            named("first"),
            named("second"),
            text("end"),
        ])
    };
    let mut input = Input::headless();
    let select = |input: &mut Input, app: &mut App, id| -> Result<()> {
        input.focus_headless(app, Some(id))?;
        input.press(app, "End")?;
        input.press(app, "Shift+ArrowLeft")
    };
    let verify = |input: &mut Input, app: &mut App, id, s: &str| -> Result<()> {
        input.settle_headless(app)?;
        assert_eq!(app.focused, Some(id));
        assert_eq!(app.scene.node(id).unwrap().text, s);
        assert_eq!(input.selection(app, id), Some((s.len(), s.len() - 1)));
        Ok(())
    };

    update(&mut app, fields(vec![]))?;
    let before = app.scene.nodes[1].id;
    let after = app.scene.nodes[2].id;
    for (id, label) in [(before, "before"), (after, "after")] {
        select(&mut input, &mut app, id)?;
        update(&mut app, initial())?;
        verify(&mut input, &mut app, id, label)?;
        update(&mut app, fields(vec![]))?;
        verify(&mut input, &mut app, id, label)?;
    }
    update(&mut app, initial())?;
    let first = app.scene.nodes[2].id;
    let second = app.scene.nodes[3].id;
    let row = app.scene.nodes[5].id;
    let inside = app.scene.nodes[6].id;
    select(&mut input, &mut app, first)?;
    let profile = FrameProfile::enabled();
    app.painter.set_profile(profile.clone());
    update(&mut app, moved())?;
    assert_eq!(profile.take().rows_reused, 2);
    assert_eq!(app.scene.index[&first], 10);
    assert_eq!(app.scene.index[&second], 11);
    assert_eq!(app.scene.index[&row], 8);
    assert_eq!(app.scene.node(inside).unwrap().parent, Some(8));
    verify(&mut input, &mut app, first, "first")?;
    select(&mut input, &mut app, inside)?;
    update(&mut app, initial())?;
    assert_eq!(app.scene.node(inside).unwrap().parent, Some(5));
    verify(&mut input, &mut app, inside, "inside")?;
    app.painter.set_selection(inside, 6, 5);
    update(&mut app, fields(vec![]))?;
    assert_eq!(app.focused, None);
    assert_eq!(app.painter.access_selection(inside), None);
    assert_eq!(app.scene.nodes[1].id, before);
    assert_eq!(app.scene.nodes[2].id, after);
    Ok(())
}

#[test]
fn tail_damage_trace_replay_and_reload_cross_empty_ranges() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let template = || {
        let mut package = package(&[Single, Children]);
        package.program.slots[0].reads = Some(vec![0]);
        package
    };
    let fields = |items, revision| vec![text("prefix"), list(items), Value::Int(revision)];
    let full = || fields(vec![text("one"), text("two")], 1);
    let mut app = mount(&dir, template(), fields(vec![], 0))?;
    let empty_bytes = app.scene.bytes;
    app.enable_tools();
    app.debug_key("F7")?;
    assert!(app.show_damage());
    for (next, count, changed) in [
        (full(), 2, json!(["Fragment@2"])),
        (fields(vec![], 2), 0, json!(["Fragment@2"])),
        (fields(vec![], 3), 0, json!([])),
    ] {
        let mut turn = trace::Turn::default();
        app.update_inner(transition(next, 0), &mut turn)?;
        let record = serde_json::to_value(turn)?;
        assert_eq!(record["executed_slots"], json!([1]));
        assert_eq!(record["changed_targets"], changed);
        assert_eq!(record["fragment_nodes"], count);
        if count != 0 {
            assert_eq!(app.inspect()["nodes"][3]["source"], "source1");
        }
    }
    let live = app.scene.index.clone();
    app.rewind(1)?;
    check(&app, &["prefix"], &[0, 1, 2, 2]);
    app.rewind(1)?;
    check(&app, &["prefix", "one", "two"], &[0, 1, 2, 4]);
    assert_eq!(app.scene.bytes, empty_bytes + 6);
    app.rewind(1)?;
    check(&app, &["prefix"], &[0, 1, 2, 2]);
    app.resume_live()?;
    assert_eq!(app.scene.index, live);
    assert_eq!(app.scene.bytes, empty_bytes);
    app.reload(template())?;
    check(&app, &["prefix"], &[0, 1, 2, 2]);
    update(&mut app, full())?;
    app.reload(template())?;
    check(&app, &["prefix", "one", "two"], &[0, 1, 2, 4]);
    Ok(())
}

fn reject(app: &mut App, message: Value, reason: &str) {
    let state = |app: &App| {
        (
            app.scene.index.clone(),
            app.scene.scope(0).offsets.clone(),
            app.scene.bytes,
            app.scene
                .nodes
                .iter()
                .map(|n| (n.id, n.parent, n.text.clone()))
                .collect::<Vec<_>>(),
            app.next_id,
            app.scene_revision,
        )
    };
    let before = state(app);
    let model = app.model.clone();
    app.vm.begin();
    let error = app.update(message).unwrap_err();
    assert!(format!("{error:#}").contains(reason), "{error:#}");
    assert_eq!(state(app), before);
    assert!(app.vm.same(&model, &app.model).unwrap());
}

#[test]
fn invalid_lists_and_failed_effect_preparation_never_publish() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let empty = || vec![list(vec![])];
    let full = || vec![list(vec![text("a"), text("b")])];
    let mut app = mount(&dir, package(&[Children]), empty())?;
    reject(&mut app, transition(full(), 999), "invalid Effect");
    update(&mut app, full())?;
    for bad in [Value::Int(1), text("single")] {
        reject(&mut app, transition(vec![bad], 0), "expected a list");
    }
    let invalid = list(vec![text("changed"), Value::Int(1)]);
    reject(
        &mut app,
        transition(vec![invalid], 0),
        "expected a glui.Node",
    );
    reject(&mut app, transition(empty(), 999), "invalid Effect");
    update(&mut app, empty())?;
    check(&app, &[], &[0, 1, 1]);
    Ok(())
}

#[test]
#[ignore = "requires the showcase package built by scripts/check-compiler.sh"]
fn compiled_showcase_notice_skips_shell_slots() -> Result<()> {
    let bytes = std::fs::read(std::env::var_os("GLUI_SHOWCASE_FIXTURE").unwrap())?;
    let p = Package::decode(&bytes).map_err(anyhow::Error::msg)?;
    let dir = tempfile::tempdir()?;
    let effects = Effects::at(&p.namespace, dir.path())?;
    let mut app = App::new(p, None, 1, effects, "showcase", None)?;
    let named = |app: &App, name: &str| {
        app.scene
            .nodes
            .iter()
            .find(|node| node.attrs.id == name)
            .map(|node| node.id)
    };
    let nav = named(&app, "nav-overlays").unwrap();
    input::activate(&mut app, nav, "click", "")?;
    let shell = app.scene.nodes[1].id;
    let selector = app.template.subs[0]
        .sites
        .iter()
        .find_map(|site| match site.content {
            Content::Branch {
                selector,
                shape: Children,
                ..
            } if site.parent == Some(0) => Some(selector),
            _ => None,
        })
        .unwrap();
    assert!(selector > 0);
    let file = app.attach_trace()?;
    assert!(named(&app, "showcase-notice-dismiss").is_none());
    let trigger = named(&app, "showcase-notice-trigger").unwrap();
    input::activate(&mut app, trigger, "click", "")?;
    assert_eq!(app.scene.nodes[1].id, shell);
    app.dispatch(named(&app, "showcase-notice-dismiss").unwrap(), "click", "")?;
    assert_eq!(app.scene.nodes[1].id, shell);
    assert!(named(&app, "showcase-notice-dismiss").is_none());
    let trace = std::fs::read_to_string(file.path())?;
    assert_eq!(trace.lines().count(), 2);
    for line in trace.lines() {
        let turn: serde_json::Value = serde_json::from_str(line)?;
        assert_eq!(turn["executed_slots"][0], selector, "{turn}");
        assert_eq!(turn["branch_switches"], 1);
    }
    Ok(())
}

fn branch(selector: usize, arms: Vec<usize>) -> Content {
    Content::Branch {
        selector,
        shape: Children,
        arms,
    }
}

fn arm(sites: Vec<Site>) -> glui_bytecode::SubTemplate {
    glui_bytecode::SubTemplate { params: 0, sites }
}

#[test]
fn nested_children_switch_beside_empty_sites_and_a_focused_suffix() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = package(&[Single, Children, Children, Children, Children, Single]);
    let sites = &mut p.template.subs[0].sites;
    let mut inner = sites.remove(3);
    let mut spread = sites.remove(3);
    sites[2].content = branch(1, vec![1, 2]);
    inner.parent = None;
    inner.content = branch(2, vec![3, 4, 5]);
    spread.parent = None;
    let label = |text: &str| Site {
        parent: None,
        modifiers: vec![],
        content: Content::Element {
            kind: Kind::Text,
            style: 0,
            text: text.into(),
            placeholder: String::new(),
            binding: None,
            click: None,
            input: None,
        },
    };
    p.template.subs.extend([
        arm(vec![]),
        arm(vec![inner, spread]),
        arm(vec![]),
        arm(vec![label("one")]),
        arm(vec![label("one"), label("two")]),
    ]);
    for (index, slot) in p.program.slots.iter_mut().enumerate() {
        slot.reads = Some(vec![index as u16]);
        if matches!(index, 2 | 3) {
            slot.owner = 2;
        }
    }
    // Construct the editor in its slot: tools cannot retain closures in history.
    p.program.slots[5].reads = Some(vec![]);
    let suffix = &mut p.program.functions[p.program.slots[5].function as usize];
    suffix.registers = 4;
    suffix.code = vec![
        Op::Text(0, "after".into()),
        Op::Text(1, String::new()),
        Op::Closure(2, 3, vec![]),
        Op::Int(3, 0),
        Op::MakeVariant(0, ViewTag::Input as u16, vec![0, 1, 2, 3]),
        Op::Return(0),
    ];
    let next = |outer, inner, items, adjacent| {
        vec![
            text("before"),
            variant(outer, vec![]),
            variant(inner, vec![]),
            list(items),
            list(adjacent),
        ]
    };
    let mut app = mount(&dir, p, next(0, 0, vec![], vec![]))?;
    update(&mut app, next(1, 0, vec![], vec![]))?;
    check(&app, &["before", "after"], &[0, 1, 2, 2, 2, 3]);
    let before = app.scene.nodes[1].id;
    let after = app.scene.nodes[2].id;
    let mut input = Input::headless();
    input.focus_headless(&mut app, Some(after))?;
    input.press(&mut app, "End")?;
    input.press(&mut app, "Shift+ArrowLeft")?;
    update(&mut app, next(1, 0, vec![], vec![]))?;
    input.settle_headless(&mut app)?;
    check(&app, &["before", "after"], &[0, 1, 2, 2, 2, 3]);
    assert_eq!(app.focused, Some(after));
    assert_eq!(input.selection(&app, after), Some((5, 4)));
    app.enable_tools();
    app.debug_key("F7")?;
    update(
        &mut app,
        next(1, 1, vec![text("spread")], vec![text("right")]),
    )?;
    check(
        &app,
        &["before", "one", "spread", "right", "after"],
        &[0, 1, 2, 4, 5, 6],
    );
    let one = app.scene.nodes[2].id;
    assert_eq!(app.inspect()["nodes"][3]["source"], "source3");
    update(&mut app, next(1, 2, vec![], vec![]))?;
    check(
        &app,
        &["before", "one", "two", "after"],
        &[0, 1, 2, 4, 4, 5],
    );
    assert_eq!(app.scene.nodes[2].id, one);
    input.settle_headless(&mut app)?;
    assert_eq!(input.selection(&app, after), Some((5, 4)));
    update(&mut app, next(0, 0, vec![], vec![]))?;
    check(&app, &["before", "after"], &[0, 1, 2, 2, 2, 3]);
    app.rewind(1)?;
    check(
        &app,
        &["before", "one", "two", "after"],
        &[0, 1, 2, 4, 4, 5],
    );
    app.rewind(1)?;
    check(
        &app,
        &["before", "one", "spread", "right", "after"],
        &[0, 1, 2, 4, 5, 6],
    );
    app.resume_live()?;
    assert_eq!(
        (app.scene.nodes[1].id, app.scene.nodes[2].id),
        (before, after)
    );
    assert_eq!(app.focused, Some(after));
    assert_eq!(input.selection(&app, after), Some((5, 4)));
    Ok(())
}

#[test]
fn empty_branch_at_capacity_charges_only_the_selected_roots() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut p = package(&[Children]);
    let sites = &mut p.template.subs[0].sites;
    let mut tail = sites.pop().unwrap();
    tail.content = branch(0, vec![1, 2, 3]);
    let root = sites[0].clone();
    let mut child = root.clone();
    child.parent = Some(0);
    sites.resize(MAX_NODES, child);
    sites.push(tail);
    p.template
        .subs
        .extend([arm(vec![]), arm(vec![]), arm(vec![root])]);
    let fields = |tag| vec![variant(tag, vec![])];
    let mut app = mount(&dir, p, fields(0))?;
    update(&mut app, fields(1))?;
    assert_eq!(app.scene.scope(2).offsets, [MAX_NODES]);
    reject(
        &mut app,
        transition(fields(2), 0),
        "scene node limit exceeded",
    );
    Ok(())
}

#[test]
fn empty_tail_costs_no_node_at_capacity() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut package = package(&[Children]);
    let sites = &mut package.template.subs[0].sites;
    let tail = sites.pop().unwrap();
    let mut column = sites[0].clone();
    column.parent = Some(0);
    sites.resize(MAX_NODES, column);
    sites.push(tail);
    let mut app = mount(&dir, package, vec![list(vec![])])?;
    update(&mut app, vec![list(vec![]), Value::Int(1)])?;
    assert_eq!(app.scene.nodes.len(), MAX_NODES);
    assert_eq!(
        app.scene.own_range(SiteRef::root(MAX_NODES)),
        MAX_NODES..MAX_NODES
    );
    reject(
        &mut app,
        transition(vec![list(vec![text("overflow")])], 0),
        "scene node limit exceeded",
    );
    Ok(())
}
