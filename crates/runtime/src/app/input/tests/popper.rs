use super::*;
use crate::app::NativeExt;
use crate::app::{access, budget::Budget, paint::fixtures::node};
use anyrender::ImageRenderer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use kurbo::{Rect, Vec2};

fn pixel(app: &mut App) -> [u8; 3] {
    sample(app, 40, 110)
}

fn sample(app: &mut App, x: usize, y: usize) -> [u8; 3] {
    let mut renderer = VelloCpuImageRenderer::new(300, 240);
    let mut pixels = Vec::new();
    renderer.reset();
    renderer.render_to_vec(
        |target| {
            app.painter
                .paint(&app.scene, target, app.size, 1., None, app.focused, None)
        },
        &mut pixels,
    );
    let index = 4 * (y * 300 + x);
    [pixels[index], pixels[index + 1], pixels[index + 2]]
}

#[test]
fn layered_subtrees_share_paint_and_hit_order_but_not_tab_order() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    app.size = (300, 240);
    let full = [
        ("position", 1),
        ("left", 0),
        ("top", 0),
        ("width", 300),
        ("height", 240),
    ];
    let mut nodes = vec![
        node(0, Kind::Column, None, &[]),
        node(1, Kind::Column, Some(0), &full),
        node(
            2,
            Kind::Button,
            Some(1),
            &[
                ("position", 1),
                ("left", 0),
                ("top", 0),
                ("width", 300),
                ("height", 240),
                ("background", 0x0000ff),
            ],
        ),
        node(
            3,
            Kind::Column,
            Some(1),
            &[
                ("position", 1),
                ("left", 20),
                ("top", 60),
                ("width", 100),
                ("height", 30),
                ("overflow", 1),
                ("opacity", 60),
            ],
        ),
        node(
            4,
            Kind::Column,
            Some(3),
            &[("width", 100), ("height", 30), ("overflow", 2)],
        ),
        // Earlier tooltip, later listbox. Both paints come from descendants.
        node(
            5,
            Kind::Column,
            Some(4),
            &[("width", 40), ("height", 30), ("overflow", 1)],
        ),
        node(
            6,
            Kind::Button,
            Some(5),
            &[("width", 40), ("height", 30), ("background", 0x00ff00)],
        ),
        node(
            7,
            Kind::Column,
            Some(4),
            &[
                ("width", 90),
                ("height", 30),
                ("overflow", 1),
                ("opacity", 60),
            ],
        ),
        node(
            8,
            Kind::Button,
            Some(7),
            &[("width", 90), ("height", 30), ("background", 0xff0000)],
        ),
        node(
            9,
            Kind::Button,
            Some(0),
            &[
                ("position", 1),
                ("left", 0),
                ("top", 0),
                ("width", 300),
                ("height", 240),
                ("background", 0xffff00),
            ],
        ),
        node(10, Kind::Button, Some(9), &[("width", 30), ("height", 20)]),
        node(11, Kind::Button, Some(9), &[("width", 30), ("height", 20)]),
    ];
    nodes[9].attrs.extra_mut().role = "listbox".into();
    for (i, role) in [
        (5, "tooltip"),
        (7, "listbox"),
        (10, "tooltip"),
        (11, "listbox"),
    ] {
        nodes[i].attrs.extra_mut().role = role.into();
        nodes[i].attrs.set(
            "anchor",
            "bottom,start,8,8,true,true,parent",
            &mut Budget::new(0, 0)?,
        )?;
    }
    nodes[7].attrs.extra_mut().tab_index = -1;
    app.scene.nodes = nodes;
    for modal in [false, true] {
        app.scene.nodes[1].attrs.modal = modal;
        app.scene.reindex();
        app.painter.structure_changed(&app.scene);
        assert_eq!(sample(&mut app, 40, 110), [0, 255, 0]);
        assert_eq!(app.painter.hit(40., 110.), Some(6));
        assert_eq!(app.painter.hit_node(40., 110.), Some(6));
        assert_eq!(app.painter.hit(90., 110.), Some(8));
        let [r, g, b] = sample(&mut app, 90, 110);
        assert!(
            r >= 150
                && if modal {
                    g == 0 && b >= 100
                } else {
                    g >= 100 && b == 0
                }
        );
        assert_eq!(
            focus::tab(&app.scene, &app.painter, Some(6), false),
            Some(8)
        );
        assert_eq!(focus::tab(&app.scene, &app.painter, Some(8), true), Some(6));
    }
    assert_eq!(sample(&mut app, 180, 110), [0, 0, 255]);
    assert_eq!(app.painter.hit_node(180., 110.), Some(2));
    assert_eq!(app.painter.hit(180., 110.), Some(2));
    let tree = access::snapshot(&app);
    for id in [5, 6, 7, 8] {
        assert!(tree.nodes.iter().any(|(key, _)| key.0 == id));
    }
    for id in [6, 8] {
        assert!(focus::can_focus(&app.scene, &app.painter, id));
        assert!(access::action_target(&app, id, accesskit::Action::Click).is_some());
    }
    for id in [10, 11] {
        assert!(app.painter.is_overlay_hidden(id));
        assert!(app.painter.visible_rect(id).is_none());
        assert!(!tree.nodes.iter().any(|(key, _)| key.0 == id));
    }
    Ok(())
}

fn find(app: &App, name: &str) -> crate::app::NodeId {
    app.scene
        .nodes
        .iter()
        .find(|n| n.attrs.id == name || n.attrs.role == name)
        .unwrap_or_else(|| panic!("missing {name}"))
        .id
}

#[test]
#[ignore = "requires the SDK fixture built by scripts/check-compiler.sh"]
fn compiled_overlay_widgets() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let bytes = std::fs::read(std::env::var_os("GLUI_OVERLAY_FIXTURE").unwrap())?;
    let package = glui_bytecode::Package::decode(&bytes).map_err(anyhow::Error::msg)?;
    let effects = crate::app::Effects::at(&package.namespace, dir.path())?;
    let mut app = App::new(package, None, 1, effects, "test", None)?;
    app.size = (300, 240);
    app.painter.prepare(&app.scene, app.size, 1.);
    let (card, trigger, list, hint, tip, option) = (
        find(&app, "card"),
        find(&app, "pick-trigger"),
        find(&app, "listbox"),
        find(&app, "hint-trigger"),
        find(&app, "tooltip"),
        find(&app, "pick-item-b"),
    );
    let rect = |id| app.painter.visible_rect(id).unwrap();
    assert_eq!(rect(list).width(), rect(trigger).width());
    assert_eq!(rect(list).width(), 180.);
    assert!(rect(list).height() >= 64.);
    assert_eq!(rect(list).y1 + 8., rect(trigger).y0);
    assert_eq!(rect(tip).y1 + 8., rect(hint).y0);
    assert!(rect(tip).y0 < rect(card).y0);
    let p = rect(tip).center();
    let hit = app.painter.hit(p.x, p.y).unwrap();
    assert!(focus::ancestors(&app.scene, hit).any(|node| node.id == tip));
    assert!(focus::can_focus(&app.scene, &app.painter, option));
    app.dispatch(option, "pointer_down", "bubbled")?;
    assert_eq!(
        app.scene.node(find(&app, "event")).unwrap().text.as_str(),
        "bubbled"
    );
    app.painter.prepare(&app.scene, app.size, 1.);
    assert!(app.painter.scroll_to(card, 0, 100));
    for id in [list, tip, option] {
        assert!(app.painter.is_overlay_hidden(id));
        assert!(app.painter.visible_rect(id).is_none());
    }
    assert!(app.painter.scroll_to(card, 0, 0));
    let mut input = Input::headless();
    input.focus_headless(&mut app, Some(trigger))?;
    input.press(&mut app, "ArrowDown")?;
    let picker = app.scene.node(find(&app, "pick-trigger")).unwrap();
    assert_eq!(picker.attrs.a11y_active_descendant, "pick-item-b");
    input.press(&mut app, "Enter")?;
    assert_eq!(
        app.scene
            .node(find(&app, "selection"))
            .unwrap()
            .text
            .as_str(),
        "b"
    );
    assert!(!app.scene.nodes.iter().any(|n| n.attrs.role == "listbox"));
    assert_eq!(app.focused, Some(find(&app, "pick-trigger")));

    for (opener, content, child) in [
        ("pop-trigger", "pop-content", "inside"),
        ("modal-trigger", "modal-content", "review"),
    ] {
        let trigger = find(&app, opener);
        input.focus_headless(&mut app, Some(trigger))?;
        input.press(&mut app, "Enter")?;
        app.painter.prepare(&app.scene, app.size, 1.);
        let surface = find(&app, content);
        assert!(app.scene.node(surface).unwrap().attrs.layer.is_some());
        let target = find(&app, child);
        input.focus_headless(&mut app, Some(target))?;
        assert_eq!(app.focused, Some(target));
        input.press(&mut app, "Escape")?;
        assert!(!app.scene.nodes.iter().any(|n| n.attrs.id == content));
        assert_eq!(app.focused, Some(find(&app, opener)));
    }
    Ok(())
}

#[test]
#[ignore = "requires the SDK fixture built by scripts/check-compiler.sh"]
fn compiled_menu_markdown() -> Result<()> {
    use accesskit::Role;
    let dir = tempfile::tempdir()?;
    let bytes = std::fs::read(std::env::var_os("GLUI_MENU_FIXTURE").unwrap())?;
    let package = glui_bytecode::Package::decode(&bytes).map_err(anyhow::Error::msg)?;
    let effects = crate::app::Effects::at(&package.namespace, dir.path())?;
    let mut app = App::new(package, None, 1, effects, "test", None)?;
    app.size = (480, 320);
    let mut text = String::new();
    let mut chunks = 0;
    for node in &app.scene.nodes {
        if !node.attrs.spans.is_empty() {
            assert!(node.attrs.selectable);
            crate::app::paint::validate_spans(&node.text, &node.attrs.spans)?;
            text.push_str(&node.text);
            chunks += 1;
        }
    }
    assert!(chunks >= 4);
    assert_eq!(text, "ab".repeat(160) + &"€".repeat(24_000));

    let mut input = Input::headless();
    let editor = find(&app, "editor");
    input.focus_headless(&mut app, Some(editor))?;
    for (key, target) in [
        ("F10", "file-trigger"),
        ("ArrowRight", "edit-trigger"),
        ("ArrowDown", "edit-item-copy"),
    ] {
        input.press(&mut app, key)?;
        assert_eq!(app.focused, Some(find(&app, target)), "after {key}");
    }
    app.painter.prepare(&app.scene, app.size, 1.);
    let tree = access::snapshot(&app);
    for (name, role) in [
        ("bar", Role::MenuBar),
        ("menu", Role::Menu),
        ("edit-trigger", Role::MenuItem),
        ("edit-item-copy", Role::MenuItem),
    ] {
        let id = find(&app, name);
        assert!(
            tree.nodes
                .iter()
                .any(|(k, n)| k.0 == id && n.role() == role),
            "{name}"
        );
    }
    let trigger = app
        .painter
        .visible_rect(find(&app, "edit-trigger"))
        .unwrap();
    let panel = app.painter.visible_rect(find(&app, "menu")).unwrap();
    assert_eq!(panel.y0, trigger.y1 + 4.);
    assert_eq!(panel.x0, trigger.x0);
    let first = find(&app, "file-trigger");
    let point = app.painter.visible_rect(first).unwrap().center();
    let hit = app.painter.hit(point.x, point.y).unwrap();
    assert!(focus::ancestors(&app.scene, hit).any(|node| node.id == first));
    input.press(&mut app, "Enter")?;
    app.tick(&mut input)?;
    assert_eq!(app.focused, Some(find(&app, "editor")));
    assert_eq!(
        app.scene.node(find(&app, "editor")).unwrap().text.as_str(),
        "copy"
    );
    input.press(&mut app, "Alt")?;
    input.press(&mut app, "ArrowDown")?;
    assert_eq!(app.focused, Some(find(&app, "file-item-new")));
    app.painter.prepare(&app.scene, app.size, 1.);
    let edit = app
        .painter
        .visible_rect(find(&app, "edit-trigger"))
        .unwrap()
        .center();
    input.pointer_move(&mut app, Position::new(edit.x, edit.y), 1., None)?;
    input.settle_headless(&mut app)?;
    assert_eq!(app.focused, Some(find(&app, "edit-item-copy")));
    input.press(&mut app, "Escape")?;
    assert_eq!(app.focused, Some(find(&app, "editor")));
    assert!(!app.scene.nodes.iter().any(|n| n.attrs.role == "menu"));
    input.press(&mut app, "F10")?;
    input.press(&mut app, "ArrowDown")?;
    app.painter.prepare(&app.scene, app.size, 1.);
    let outside = Position::new(400., 200.);
    for state in [ElementState::Pressed, ElementState::Released] {
        input.pointer_button(&mut app, None, MouseButton::Left, outside, state, None)?;
    }
    input.settle_headless(&mut app)?;
    assert_eq!(app.focused, Some(find(&app, "editor")));
    assert!(!app.scene.nodes.iter().any(|n| n.attrs.role == "menu"));
    let link = find(&app, "link");
    input.focus_headless(&mut app, Some(link))?;
    input.press(&mut app, "Enter")?;
    assert_eq!(
        app.scene.node(find(&app, "editor")).unwrap().text.as_str(),
        "#section"
    );
    Ok(())
}

#[test]
fn parent_popup_escapes_clip_and_scroll_updates_every_consumer() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    app.size = (300, 240);
    app.scene.nodes = vec![
        node(0, Kind::Column, None, &[]),
        node(
            1,
            Kind::Column,
            Some(0),
            &[
                ("position", 1),
                ("left", 0),
                ("top", 0),
                ("width", 100),
                ("height", 100),
                ("overflow", 2),
                ("start", 0),
            ],
        ),
        node(2, Kind::Column, Some(1), &[("width", 100), ("height", 60)]),
        node(3, Kind::Column, Some(1), &[("width", 40), ("height", 30)]),
        node(4, Kind::Column, Some(3), &[("width", 60), ("height", 30)]),
        node(
            5,
            Kind::Button,
            Some(4),
            &[("width", 60), ("height", 30), ("background", 0xff0000)],
        ),
        node(6, Kind::Column, Some(1), &[("width", 100), ("height", 300)]),
        node(
            7,
            Kind::Button,
            Some(0),
            &[
                ("position", 1),
                ("left", 160),
                ("top", 10),
                ("width", 60),
                ("height", 30),
            ],
        ),
    ];
    app.scene.nodes[4].attrs.set(
        "anchor",
        "bottom,start,8,8,true,true,parent",
        &mut Budget::new(0, 0)?,
    )?;
    app.scene.nodes[4].attrs.extra_mut().tab_index = 0;
    app.scene.nodes[5].attrs.extra_mut().a11y_live = Some(crate::app::events::LiveMode::Assertive);
    app.scene.nodes[0].attrs.extra_mut().direction = "ltr".into();
    app.scene.reindex();
    app.painter.structure_changed(&app.scene);
    let mut input = Input::headless();
    input.focus_headless(&mut app, Some(5))?;
    assert_eq!(app.focused, Some(5));
    assert_eq!(
        app.painter.visible_rect(5),
        Some(Rect::new(30., 98., 90., 128.))
    );
    assert_eq!(app.painter.hit(40., 110.), Some(5));
    assert_eq!(pixel(&mut app), [255, 0, 0]);
    assert!(access::action_target(&app, 5, accesskit::Action::Click).is_some());
    assert!(
        access::snapshot(&app)
            .nodes
            .iter()
            .any(|(id, node)| { id.0 == 5 && node.live() == Some(accesskit::Live::Assertive) })
    );
    let runs = app.painter.layout_runs;
    assert!(app.painter.access_scroll_by(1, Vec2::new(0., 10.75)));
    assert_eq!(app.painter.visible_rect(5).unwrap().y0, 87.);
    assert!(app.painter.scroll_at(10., 20., 10.));
    assert_eq!(app.painter.visible_rect(5).unwrap().y0, 77.);
    assert!(app.painter.scroll_to(1, 0, 89));
    assert_eq!(app.painter.visible_rect(5).unwrap().y0, 9.);
    input.hit_hover(&mut app, Some(Position::new(40., 15.)));
    assert_eq!(app.hovered, Some(5));
    assert!(app.painter.scroll_to(1, 0, 90));
    assert_eq!(app.painter.layout_runs, runs);
    assert!(app.painter.anchor_diagnostics().is_empty());
    assert_ne!(app.painter.hit(40., 15.), Some(5));
    assert_eq!(pixel(&mut app), [255; 3]);
    input.settle_headless(&mut app)?;
    assert_eq!(app.focused, Some(7));
    assert_ne!(app.hovered, Some(5));
    let tree = access::snapshot(&app);
    for id in [4, 5] {
        assert!(app.painter.is_overlay_hidden(id));
        assert_eq!(app.painter.visible_rect(id), None);
        assert!(!focus::can_focus(&app.scene, &app.painter, id));
        assert!(input.focus_headless(&mut app, Some(id)).is_err());
        assert!(!tree.nodes.iter().any(|(key, _)| key.0 == id));
        assert!(access::action_target(&app, id, accesskit::Action::Focus).is_none());
    }
    assert!(access::action_target(&app, 5, accesskit::Action::Click).is_none());
    assert_eq!(focus::tab(&app.scene, &app.painter, None, false), Some(7));
    assert!(app.painter.scroll_to(1, 0, 0));
    assert!(!app.painter.is_overlay_hidden(5));
    assert_eq!(app.painter.hit(40., 110.), Some(5));
    assert_eq!(app.painter.layout_runs, runs);
    Ok(())
}

fn attr(app: &mut App, index: usize, key: &str, value: &str) -> Result<()> {
    let node = &mut app.scene.nodes[index];
    let mut budget = Budget::new(1, crate::app::budget::retained_bytes(node))?;
    node.attrs.set(key, value, &mut budget)
}

fn commit_scene(app: &mut App) {
    app.scene.bytes = app
        .scene
        .nodes
        .iter()
        .map(crate::app::budget::retained_bytes)
        .sum();
    app.scene.reindex();
    app.painter.structure_changed(&app.scene);
    prepare_pointer(app, None, true);
}

fn listen(app: &mut App, index: usize, name: &str, function: u16) -> Result<()> {
    app.scene.nodes[index]
        .attrs
        .handlers
        .push(crate::app::events::Handler {
            name: name.into(),
            capture: false,
            callback: app.vm.call(function, &[])?,
        });
    Ok(())
}

fn button(input: &mut Input, app: &mut App, point: Position, state: ElementState) -> Result<()> {
    input.pointer_button(app, None, MouseButton::Left, point, state, None)?;
    input.settle_headless(app)
}

// A fragment update both closes the surface and replaces the button under the pointer.
fn dismissing_app(path: &std::path::Path, event: &str, kind: &str) -> Result<App> {
    use glui_bytecode::{Function, Op};
    let mut package = list_package(false, &["A", "B", "popup"], &["C", "B", "D"]);
    let sites = &mut package.template.subs[0].sites;
    sites[0].parent = Some(0);
    sites.insert(0, editor_package().template.subs[0].sites.remove(0));
    package.program.functions.extend([
        Function {
            name: "dismiss".into(),
            arity: 1,
            registers: 3,
            code: vec![
                Op::Text(0, "move".into()),
                Op::Bool(1, false),
                Op::MakeVariant(2, 0, vec![0, 1]),
                Op::Return(2),
            ],
            locations: vec![],
        },
        Function {
            name: "listener".into(),
            arity: 0,
            registers: 1,
            code: vec![Op::Closure(0, 5, vec![]), Op::Return(0)],
            locations: vec![],
        },
        Function {
            name: "parent".into(),
            arity: 1,
            registers: 3,
            code: vec![
                Op::Text(0, "parent".into()),
                Op::Bool(1, false),
                Op::MakeVariant(2, 0, vec![0, 1]),
                Op::Return(2),
            ],
            locations: vec![],
        },
        Function {
            name: "parent_listener".into(),
            arity: 0,
            registers: 1,
            code: vec![Op::Closure(0, 7, vec![]), Op::Return(0)],
            locations: vec![],
        },
    ]);
    let effects = crate::app::Effects::at(&package.namespace, path)?;
    let mut app = App::new(package, None, 1, effects, "test", None)?;
    attr(&mut app, 4, "layer", kind)?;
    listen(&mut app, 4, event, 6)?;
    commit_scene(&mut app);
    Ok(app)
}

fn surfaces(path: &std::path::Path, stop: bool) -> Result<App> {
    let mut app = scroll_app(path, stop)?;
    app.size = (300, 240);
    let control = |id, parent, left, color| {
        let mut item = node(
            id,
            Kind::Button,
            Some(parent),
            &[
                ("position", 1),
                ("left", left),
                ("top", 0),
                ("width", 50),
                ("height", 50),
                ("background", color),
            ],
        );
        item.click = Some(glui_vm::Value::string("clicked"));
        item
    };
    app.scene.nodes = vec![
        node(0, Kind::Column, None, &[]),
        control(1, 0, 0, 0x0000ff),
        control(2, 0, 60, 0x0000ff),
        node(
            3,
            Kind::Column,
            Some(0),
            &[
                ("position", 1),
                ("left", 60),
                ("top", 0),
                ("width", 50),
                ("height", 50),
            ],
        ),
        control(4, 3, 0, 0xff0000),
        control(5, 0, 120, 0x00ff00),
    ];
    for (index, name) in ["base", "trigger", "behind", "panel", "item", "other"]
        .iter()
        .enumerate()
    {
        attr(&mut app, index, "id", name)?;
    }
    attr(&mut app, 3, "layer", "non_modal")?;
    attr(&mut app, 3, "layer_trigger", "trigger")?;
    Ok(app)
}

#[test]
fn nested_layer_escape_closes_only_top_layer() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = dismissing_app(dir.path(), "layer_escape", "non_modal")?;
    attr(&mut app, 0, "id", "parent")?;
    attr(&mut app, 0, "layer", "non_modal")?;
    attr(&mut app, 4, "layer_parent", "parent")?;
    listen(&mut app, 0, "layer_escape", 8)?;
    commit_scene(&mut app);
    let popup = app.scene.nodes[4].id;
    let parent = app.scene.nodes[0].id;
    let mut input = Input::headless();
    let mut escape = KeyEvent {
        physical_key: KeyCode(1),
        logical_key: Key::Named("Escape"),
        key_without_modifiers: Key::Named("Escape"),
        location: Default::default(),
        text_with_all_modifiers: None,
        text: None,
        state: ElementState::Pressed,
        repeat: false,
    };
    input.key(&mut app, None, &escape)?;
    input.settle_headless(&mut app)?;
    escape.repeat = true;
    input.key(&mut app, None, &escape)?;
    escape.state = ElementState::Released;
    input.key(&mut app, None, &escape)?;
    assert!(app.scene.node(popup).is_none());
    assert!(app.scene.node(parent).unwrap().attrs.layer.is_some());
    assert_eq!(app.model.text()?, "move");
    input.press(&mut app, "Escape")?;
    assert_eq!(app.model.text()?, "parent");
    Ok(())
}

#[test]
fn child_layer_counts_as_inside_parent() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = surfaces(dir.path(), false)?;
    attr(&mut app, 5, "layer", "non_modal")?;
    attr(&mut app, 5, "layer_parent", "panel")?;
    attr(&mut app, 5, "layer_trigger", "item")?;
    listen(&mut app, 3, "pointer_down_outside", 3)?;
    listen(&mut app, 5, "pointer_down_outside", 3)?;
    commit_scene(&mut app);
    let mut input = Input::headless();
    for x in [130., 70.] {
        button(
            &mut input,
            &mut app,
            Position::new(x, 10.),
            ElementState::Pressed,
        )?;
        assert!(matches!(app.model, glui_vm::Value::Int(0)));
        input.cancel_pointer(&mut app, 1.)?;
    }
    Ok(())
}

#[test]
fn outside_pointer_pass_retargets_after_close() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = dismissing_app(dir.path(), "pointer_down_outside", "non_modal")?;
    let before = app.scene.nodes[2].id;
    let point = app.painter.visible_rect(before).unwrap().center();
    let mut input = Input::headless();
    button(&mut input, &mut app, point, ElementState::Pressed)?;
    let after = app.scene.nodes[2].id;
    assert_ne!(after, before);
    assert_eq!(app.focused, Some(after));
    assert_eq!(input.pointer.pressed[0].target, after);
    button(&mut input, &mut app, point, ElementState::Released)?;
    assert_eq!(app.focused, Some(after));
    Ok(())
}

#[test]
fn outside_pointer_block_never_clicks_through() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = dismissing_app(dir.path(), "pointer_down_outside", "modal")?;
    let point = app
        .painter
        .visible_rect(app.scene.nodes[2].id)
        .unwrap()
        .center();
    let mut input = Input::headless();
    button(&mut input, &mut app, point, ElementState::Pressed)?;
    assert_eq!(app.model.text()?, "move");
    assert!(input.pointer.pressed.is_empty());
    app.scene.nodes[2].kind = Kind::Button;
    app.scene.nodes[2].click = Some(glui_vm::Value::string("clicked"));
    button(&mut input, &mut app, point, ElementState::Released)?;
    assert_eq!(app.model.text()?, "move");

    for (kind, policy) in [("non_modal", "pass"), ("modal", "ignore")] {
        let mut app = surfaces(dir.path(), true)?;
        attr(&mut app, 3, "layer", kind)?;
        attr(&mut app, 3, "outside_pointer", policy)?;
        listen(&mut app, 3, "pointer_down_outside", 3)?;
        commit_scene(&mut app);
        let mut input = Input::headless();
        for state in [ElementState::Pressed, ElementState::Released] {
            button(&mut input, &mut app, Position::new(130., 10.), state)?;
        }
        if policy == "pass" {
            assert_eq!(app.model.text()?, "70,10");
        } else {
            assert!(matches!(app.model, glui_vm::Value::Int(0)));
        }
    }
    Ok(())
}

#[test]
fn outside_focus_preserves_destination() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for stop in [false, true] {
        let mut app = surfaces(dir.path(), stop)?;
        listen(&mut app, 3, "focus_outside", 3)?;
        commit_scene(&mut app);
        let mut input = Input::headless();
        input.focus_headless(&mut app, Some(4))?;
        input.press(&mut app, "Tab")?;
        assert_eq!(app.model.text()?, "other");
        assert_eq!(app.focused, Some(if stop { 4 } else { 5 }));
        if !stop {
            attr(&mut app, 3, "inert", "true")?;
            commit_scene(&mut app);
            input.settle_headless(&mut app)?;
            assert_eq!(app.focused, Some(5));
        }
    }
    Ok(())
}

#[test]
fn non_modal_unmount_restores_trigger() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = surfaces(dir.path(), false)?;
    commit_scene(&mut app);
    let mut input = Input::headless();
    input.focus_headless(&mut app, Some(4))?;
    app.scene.nodes.truncate(3);
    commit_scene(&mut app);
    input.settle_headless(&mut app)?;
    assert_eq!(app.focused, Some(1));
    Ok(())
}

#[test]
fn modal_traps_focus_across_logical_child_layers() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = surfaces(dir.path(), false)?;
    attr(&mut app, 3, "layer", "modal")?;
    attr(&mut app, 5, "layer", "non_modal")?;
    attr(&mut app, 5, "layer_parent", "panel")?;
    commit_scene(&mut app);
    let mut input = Input::headless();
    input.settle_headless(&mut app)?;
    assert_eq!(app.focused, Some(4));
    for id in [5, 4] {
        input.press(&mut app, "Tab")?;
        assert_eq!(app.focused, Some(id));
    }
    let tree = access::snapshot(&app);
    assert!(tree.nodes.iter().any(|(key, _)| key.0 == 5));
    assert!(!tree.nodes.iter().any(|(key, _)| key.0 == 2));
    Ok(())
}

#[test]
fn inert_exit_surface_paints_without_interception() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = surfaces(dir.path(), false)?;
    attr(&mut app, 3, "inert", "true")?;
    commit_scene(&mut app);
    assert_eq!(sample(&mut app, 70, 10), [255, 0, 0]);
    assert_eq!(app.painter.hit_node(70., 10.), Some(2));
    assert_eq!(
        focus::tab(&app.scene, &app.painter, Some(2), false),
        Some(5)
    );
    assert!(
        !access::snapshot(&app)
            .nodes
            .iter()
            .any(|(key, _)| matches!(key.0, 3 | 4))
    );
    Ok(())
}

#[test]
fn inert_cancels_existing_pointer_capture() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = surfaces(dir.path(), false)?;
    listen(&mut app, 4, "pointer_cancel", 3)?;
    commit_scene(&mut app);
    let mut input = Input::headless();
    let point = Position::new(70., 10.);
    button(&mut input, &mut app, point, ElementState::Pressed)?;
    assert_eq!(input.pointer.pressed[0].target, 4);
    attr(&mut app, 3, "inert", "true")?;
    commit_scene(&mut app);
    input.settle_headless(&mut app)?;
    assert!(input.pointer.pressed.is_empty());
    assert_eq!(app.model.text()?, "10,10");
    button(&mut input, &mut app, point, ElementState::Released)?;
    assert_eq!(app.model.text()?, "10,10");
    Ok(())
}

#[test]
fn invalid_layer_graph_cannot_escape_modal_boundary() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for (name, parent) in [
        ("behind", "panel"),
        ("other", "missing"),
        ("other", "other"),
        ("", "panel"),
    ] {
        let mut app = surfaces(dir.path(), false)?;
        attr(&mut app, 3, "layer", "modal")?;
        attr(&mut app, 5, "id", name)?;
        attr(&mut app, 5, "layer", "non_modal")?;
        attr(&mut app, 5, "layer_parent", parent)?;
        commit_scene(&mut app);
        assert!(app.scene.blocked(5));
        assert_eq!(
            focus::tab(&app.scene, &app.painter, Some(4), false),
            Some(4)
        );
        assert!(access::action_target(&app, 5, accesskit::Action::Click).is_none());
    }
    Ok(())
}
