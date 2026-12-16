use super::*;
use crate::app::NativeExt;
use crate::app::{Effects, ScrollFailure, access};
use glui_bytecode::{Content, Op, Site, Style, abi::Effect};
use glui_vm::Value;
use kurbo::Vec2;

fn command(tag: Effect, fields: Vec<Value>) -> Value {
    Value::variant(tag as u16, fields).unwrap()
}

fn scroll(id: &str, x: i64, y: i64) -> Value {
    command(
        Effect::ScrollTo,
        vec![Value::string(id), Value::Int(x), Value::Int(y)],
    )
}

fn reveal(id: &str) -> Value {
    command(Effect::ScrollIntoView, vec![Value::string(id)])
}

fn batch(commands: Vec<Value>) -> Value {
    command(Effect::Batch, vec![Value::sequence(commands).unwrap()])
}

fn style(properties: &[(&str, i64)]) -> Style {
    let mut style = Style::default();
    for &(name, value) in properties {
        style
            .property(Default::default(), name, [value, 0, 0, 0])
            .unwrap();
    }
    style
}

// Init scrolls the root; update returns the incoming command with the same model.
fn panes(storage: &std::path::Path) -> Result<App> {
    let mut package = crate::app::input::editor_package();
    package.program.subscriptions = None;
    package.program.functions[0].code = vec![
        Op::Text(0, "list".into()),
        Op::Int(1, 0),
        Op::Int(2, 20),
        Op::MakeVariant(3, Effect::ScrollTo as u16, vec![0, 1, 2]),
        Op::MakeVariant(0, 0, vec![1, 3]),
        Op::Return(0),
    ];
    package.program.functions[1].code = vec![Op::MakeVariant(2, 0, vec![0, 1]), Op::Return(2)];
    package.template.styles[0] = style(&[("start", 0)]);
    for (parent, width, height, overflow) in [
        (0, 300, 300, 1),
        (0, 100, 100, 2),
        (2, 100, 200, 0),
        (2, 100, 40, 0),
    ] {
        let index = package.template.styles.len();
        package.template.styles.push(style(&[
            ("width", width),
            ("height", height),
            ("start", 0),
            ("overflow", overflow),
        ]));
        package.template.subs[0].sites.push(Site {
            parent: Some(parent),
            content: Content::Element {
                kind: Kind::Column,
                style: index as _,
                text: String::new(),
                placeholder: String::new(),
                binding: None,
                click: None,
                input: None,
            },
            modifiers: vec![],
        });
    }
    let effects = Effects::at(&package.namespace, storage)?;
    let mut app = App::new(package, None, 1, effects, "test", None)?;
    app.size = (100, 100);
    for (node, id) in app
        .scene
        .nodes
        .iter_mut()
        .zip(["list", "top", "inner", "space", "row"])
    {
        node.attrs.id = id.into();
    }
    app.scene.nodes[1].attrs.extra_mut().tab_index = 0;
    Ok(app)
}

fn offset(app: &App, index: usize) -> Vec2 {
    app.painter
        .access_scroll(app.scene.nodes[index].id)
        .unwrap()
        .0
}

#[test]
fn startup_and_update_scroll_in_their_first_layout() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = panes(dir.path())?;
    let mut input = Input::headless();
    assert!(!app.effects.is_idle());
    assert!(
        app.deadline()
            .is_some_and(|at| at <= crate::time::Instant::now())
    );
    assert!(app.tick(&mut input)?);
    assert_eq!(offset(&app, 0), Vec2::new(0., 20.));
    assert!(app.effects.is_idle());
    app.update(scroll("list", 50, 120))?;
    app.painter.prepare(&app.scene, (200, 200), 2.);
    input.post_layout(&mut app);
    assert_eq!(offset(&app, 0), Vec2::new(100., 240.));
    app.update(scroll("list", -10, 900))?;
    app.painter.prepare(&app.scene, (200, 200), 2.);
    input.post_layout(&mut app);
    assert_eq!(offset(&app, 0), Vec2::new(0., 600.));
    Ok(())
}

#[test]
fn reverse_range_clamps_at_both_ends() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = panes(dir.path())?;
    // Align at the bottom so overflow extends above the viewport.
    app.scene.nodes[0].style = style(&[("direction", 4), ("main", 3), ("overflow", 2)]).into();
    let mut input = Input::headless();
    for (y, expected) in [(-120, -120.), (-800, -300.), (10, 0.)] {
        app.update(scroll("list", 0, y))?;
        input.settle_headless(&mut app)?;
        assert_eq!(offset(&app, 0).y, expected);
    }
    Ok(())
}

#[test]
fn nested_reveal_and_explicit_scroll_follow_batch_order_after_focus() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = panes(dir.path())?;
    let mut input = Input::headless();
    app.update(reveal("row"))?;
    input.settle_headless(&mut app)?;
    assert_eq!(offset(&app, 0).y, 300.);
    assert_eq!(offset(&app, 2).y, 140.);
    let row = app.scene.nodes[4].id;
    assert_eq!(app.painter.visible_rect(row).unwrap().y0, 60.);
    app.update(batch(vec![reveal("list"), reveal("row")]))?;
    input.settle_headless(&mut app)?;
    assert!(app.scroll_diagnostics().is_empty());
    assert_eq!(offset(&app, 0).y, 300.);
    app.update(batch(vec![
        command(Effect::Focus, vec![Value::string("top")]),
        scroll("list", 0, 300),
    ]))?;
    input.settle_headless(&mut app)?;
    assert_eq!(app.focused, Some(app.scene.nodes[1].id));
    assert_eq!(offset(&app, 0).y, 300.);
    app.update(batch(vec![
        scroll("list", 0, 10),
        reveal("row"),
        scroll("list", 0, 80),
    ]))?;
    input.settle_headless(&mut app)?;
    assert_eq!(offset(&app, 0).y, 80.);
    Ok(())
}

#[test]
fn rejected_targets_are_coalesced_in_order_and_never_retried() -> Result<()> {
    use ScrollFailure::*;
    let dir = tempfile::tempdir()?;
    let mut app = panes(dir.path())?;
    let mut input = Input::headless();
    app.update(batch(vec![
        scroll("later", 0, 10),
        reveal("unknown"),
        scroll("top", 0, 50),
        scroll("space", 0, 50),
        scroll("later", 0, 120),
    ]))?;
    input.settle_headless(&mut app)?;
    let failures: Vec<_> = app
        .scroll_diagnostics()
        .iter()
        .map(|d| (d.id.as_str(), &d.reason))
        .collect();
    assert_eq!(
        failures,
        [
            ("unknown", &Missing),
            ("top", &NotScrollable),
            ("space", &NotScrollable),
            ("later", &Missing)
        ]
    );
    assert!(app.effects.is_idle());
    assert!(app.painter.access_scroll(app.scene.nodes[1].id).is_none());
    app.scene.nodes[2].attrs.id = "later".into();
    app.update(reveal("list"))?;
    input.settle_headless(&mut app)?;
    assert_eq!(offset(&app, 2).y, 0.);
    app.scene.modal = Some(1);
    app.update(batch(vec![scroll("later", 0, 80), reveal("row")]))?;
    input.settle_headless(&mut app)?;
    assert_eq!(
        app.scroll_diagnostics()
            .iter()
            .map(|d| &d.reason)
            .collect::<Vec<_>>(),
        [&Blocked, &Blocked]
    );
    assert_eq!(offset(&app, 2).y, 0.);
    Ok(())
}

#[test]
fn cancellation_precedes_coalescing_and_sequence_continues() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = panes(dir.path())?;
    let key = || Value::string("owner");
    let commands = vec![
        scroll("list", 0, 50),
        command(Effect::Named, vec![key(), scroll("list", 0, 100)]),
        command(Effect::Scope, vec![key(), reveal("row")]),
        command(Effect::CancelScope, vec![key()]),
        command(Effect::Cancel, vec![key()]),
    ];
    app.update(command(Effect::Sequence, vec![Value::sequence(commands)?]))?;
    Input::headless().settle_headless(&mut app)?;
    assert_eq!(offset(&app, 0).y, 50.);
    assert_eq!(offset(&app, 2).y, 0.);
    assert!(app.effects.is_idle());
    Ok(())
}

#[test]
fn scroll_refreshes_hit_caret_and_access_tree_in_one_pass() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    app.size = (180, 100);
    app.scene.nodes[0].attrs.id = "list".into();
    for node in &mut app.scene.nodes[1..] {
        node.style = style(&[("height", 80), ("width", 160)]).into();
    }
    let mut input = Input::headless();
    let title = app.scene.nodes[1].id;
    let body = app.scene.nodes[2].id;
    input.focus_headless(&mut app, Some(title))?;
    let before = ime::cursor_area(&app, title).unwrap();
    input.hit_hover(&mut app, Some(Position::new(50., 70.)));
    assert_eq!(app.hovered, Some(title));
    let job = app.effects.prepare(&scroll("list", 0, 20))?;
    app.effects.submit_prepared(job);
    input.settle_headless(&mut app)?;
    assert_eq!(app.hovered, Some(body));
    assert_eq!(app.painter.visible_rect(body).unwrap().y0, 60.);
    assert_eq!(ime::cursor_area(&app, title).unwrap().y0, before.y0 - 20.);
    let tree = access::snapshot(&app);
    let (_, list) = tree
        .nodes
        .iter()
        .find(|(id, _)| id.0 == app.scene.nodes[0].id)
        .unwrap();
    assert_eq!(list.scroll_y(), Some(20.));
    Ok(())
}
