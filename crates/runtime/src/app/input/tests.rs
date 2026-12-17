use super::ime::ime_context;
use super::state::Position;
use super::*;
use crate::app::NativeExt;
use crate::app::{App, Kind};
use anyhow::Result;

mod access;
mod drag;
mod popper;
mod scroll;

fn editor_app(storage: &std::path::Path) -> Result<App> {
    use glui_bytecode::{Content, Function, Op, Site, Slot};
    let mut package = editor_package();
    // Both controls display the model. Input echoes the new text; submit sends
    // a distinct message so an accidental submit cannot pass as an edit.
    for code in [
        vec![Op::Text(0, "submitted".into()), Op::Return(0)],
        vec![Op::Closure(0, 3, vec![]), Op::Return(0)],
    ] {
        package.program.functions.push(Function {
            name: format!("binding{}", package.program.functions.len()),
            arity: 1,
            registers: 1,
            code,
            locations: vec![],
        });
    }
    package.program.functions.extend([
        Function {
            name: "stop".into(),
            arity: 1,
            registers: 3,
            code: vec![
                Op::Bool(1, true),
                Op::MakeVariant(2, 0, vec![0, 1]),
                Op::Return(2),
            ],
            locations: vec![],
        },
        Function {
            name: "listener".into(),
            arity: 0,
            registers: 1,
            code: vec![Op::Closure(0, 6, vec![]), Op::Return(0)],
            locations: vec![],
        },
    ]);
    for base in [0, 3] {
        package.program.slots.extend([3, 4, 5].map(|function| Slot {
            function,
            reads: None,
            owner: 0,
            inputs: vec![],
            kind: glui_bytecode::SlotKind::Binding,
        }));
        package.template.subs[0].sites.push(Site {
            parent: Some(0),
            content: Content::Element {
                kind: Kind::Input,
                style: 0,
                text: String::new(),
                placeholder: String::new(),
                binding: Some(base),
                click: Some(base + 1),
                input: Some(base + 2),
            },
            modifiers: vec![],
        });
    }
    let effects = crate::app::Effects::at(&package.namespace, storage)?;
    let mut app = App::new(package, None, 1, effects, "test", None)?;
    app.scene.nodes[1].attrs.id = "title".into();
    app.scene.nodes[1].attrs.extra_mut().label = "Title".into();
    app.scene.nodes[2].attrs.id = "body".into();
    app.scene.nodes[2].attrs.extra_mut().label = "Body".into();
    app.scene.nodes[2].attrs.extra_mut().mode = "multiline".into();
    Ok(app)
}

// Echo input edits through the model. A separate update changes the visible
// rows, like a wheel event, without changing the text shared by A and B.
fn list_app(storage: &std::path::Path, keyed: bool, moved: &[&str]) -> Result<App> {
    let package = list_package(keyed, &["A", "B"], moved);
    let effects = crate::app::Effects::at(&package.namespace, storage)?;
    App::new(package, None, 1, effects, "test", None)
}

fn list_package(keyed: bool, initial: &[&str], moved: &[&str]) -> glui_bytecode::Package {
    use glui_bytecode::{Content, Function, Op, Slot, ViewTag};

    let mut package = editor_package();
    package.template.subs[0].sites[0].content = Content::Fragment {
        slot: 0,
        shape: glui_bytecode::FragmentShape::Node,
    };
    package.program.slots.push(Slot {
        function: 4,
        reads: None,
        owner: 0,
        inputs: vec![],
        kind: glui_bytecode::SlotKind::Binding,
    });
    let mut code = vec![
        Op::Text(1, "move".into()),
        Op::Eq(1, 0, 1),
        Op::SwitchTag(1, vec![], Some(3)),
    ];
    for (moving, names) in [(false, initial), (true, moved)] {
        if moving {
            code[2] = Op::SwitchTag(1, vec![(1, code.len() as u16)], Some(3));
        }
        let mut rows = Vec::new();
        for &name in names {
            let dst = 7 + rows.len() as u16;
            code.extend([
                Op::Text(1, name.into()),
                Op::Text(2, if name == "A" { "updated" } else { "same" }.into()),
                Op::Text(3, String::new()),
                Op::Closure(4, 3, vec![]),
            ]);
            let text = if name == "A" && !moving { 0 } else { 2 };
            code.push(Op::MakeVariant(
                5,
                ViewTag::Input as u16,
                vec![text, 3, 4, 3],
            ));
            if keyed {
                // A new closure captures the changed subtree, not just the key.
                code.extend([
                    Op::List(5, vec![5], None),
                    Op::MakeVariant(5, ViewTag::Row as u16, vec![5]),
                    Op::Closure(6, 3, vec![5]),
                    Op::MakeVariant(dst, 0, vec![1, 6]),
                ]);
            } else {
                code.extend([
                    Op::Text(6, "id".into()),
                    Op::MakeVariant(6, 0, vec![6, 1]),
                    Op::MakeVariant(dst, ViewTag::Decorated as u16, vec![5, 6]),
                ]);
            }
            rows.push(dst);
        }
        let tag = if keyed {
            ViewTag::Keyed
        } else {
            ViewTag::Column
        };
        code.extend([
            Op::List(0, rows, None),
            Op::MakeVariant(0, tag as u16, vec![0]),
            Op::Return(0),
        ]);
    }
    package.program.functions.push(Function {
        name: "rows".into(),
        arity: 1,
        registers: 7 + initial.len().max(moved.len()) as u16,
        code,
        locations: vec![],
    });
    package
}

#[test]
fn profile_counts_keyed_work_and_only_shapes_invalidated_text() -> Result<()> {
    use crate::app::{FrameProfile, Stage::*};

    let dir = tempfile::tempdir()?;
    let mut app = list_app(dir.path(), true, &["B", "C"])?;
    let profile = FrameProfile::enabled();
    app.painter.set_profile(profile.clone());
    app.painter.prepare(&app.scene, app.size, 1.);
    let initial = profile.take();
    assert_eq!((initial.nodes_styled, initial.text_shaped), (5, 2));

    let start = crate::time::Instant::now();
    app.update(glui_vm::Value::string("move"))?;
    app.painter.prepare(&app.scene, app.size, 1.);
    let work = profile.take();
    assert_eq!(
        (work.rows_created, work.rows_reused, work.rows_removed),
        (1, 1, 1)
    );
    assert_eq!(work.text_shaped, 1);
    assert!(work.us(Update) >= work.us(RowEval) + work.us(Fragment) + work.us(SceneCommit));
    assert!(work.us(Layout) >= work.us(Style) + work.us(Taffy) + work.us(Geometry));
    assert!(work.us(Update) + work.us(Layout) <= start.elapsed().as_micros() as u64);

    // No responsive rules: resizing only changes layout.
    let resized = (app.size.0 + 1, app.size.1);
    app.painter.prepare(&app.scene, resized, 1.);
    let resize = profile.take();
    assert_eq!(
        (
            resize.nodes_styled,
            resize.nodes_style_changed,
            resize.text_shaped
        ),
        (0, 0, 0)
    );
    let node = &mut app.scene.nodes[4];
    node.attrs.extra_mut().direction = "rtl".into();
    app.painter.invalidate(node.id);
    app.painter.prepare(&app.scene, resized, 1.);
    let change = profile.take();
    assert_eq!(
        (
            change.nodes_styled,
            change.nodes_style_changed,
            change.text_shaped
        ),
        (1, 1, 1)
    );
    Ok(())
}

#[test]
fn scrolling_one_row_or_shifting_named_inputs_never_transfers_undo() -> Result<()> {
    use super::state::Press;
    for keyed in [true, false] {
        let dir = tempfile::tempdir()?;
        let mut app = list_app(dir.path(), keyed, &["B", "C"])?;
        let mut input = Input::headless();
        let stride = if keyed { 2 } else { 1 };
        let a = app.scene.nodes[stride].id;
        let b = app.scene.nodes[2 * stride].id;
        input.focus_headless(&mut app, Some(a))?;
        input.fill(&mut app, a, "same")?;
        assert_eq!(
            app.scene.node(a).unwrap().text,
            app.scene.node(b).unwrap().text
        );
        input.pointer.hover = Some(a);
        input.pointer.hit = Some(a);
        input.pointer.press(Press::new(
            MouseButton::Left,
            None,
            a,
            a,
            Position::default(),
            (0., 0.),
        ));
        app.hovered = Some(a);
        app.pressed = Some(a);
        app.painter.set_preedit(a, "文".into(), None);
        input.ime.field = Some(a);

        app.update(glui_vm::Value::string("move"))?;
        assert_eq!((app.hovered, app.focused, app.pressed), (None, None, None));
        input.settle_headless(&mut app)?;
        assert_eq!(app.scene.nodes[stride].id, b);
        assert!(app.scene.node(a).is_none());
        assert!(!input.editors.contains_key(&a));
        assert!(input.pointer.pressed.is_empty());
        assert_eq!(
            (input.pointer.hit, input.pointer.hover, input.ime.field),
            (None, None, None)
        );
        assert!(!app.painter.is_composing());
        input.focus_headless(&mut app, Some(b))?;
        input.press(&mut app, "Ctrl+Z")?;
        assert_eq!(app.scene.node(b).unwrap().text, "same");
        assert_eq!(app.model.text()?, "move");
    }
    Ok(())
}

#[test]
fn retained_editor_keeps_active_composition_and_history_through_keyed_moves() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for moved in [&["B", "A"][..], &["C", "B", "A"]] {
        let mut app = list_app(dir.path(), true, moved)?;
        let mut input = Input::headless();
        let a = app.scene.nodes[2].id;
        input.focus_headless(&mut app, Some(a))?;
        input.fill(&mut app, a, "updated")?;
        input.press(&mut app, "Shift+ArrowLeft")?;
        app.painter.set_preedit(a, "文".into(), None);
        input.ime.field = Some(a);

        for (message, index) in [("move", moved.len() * 2), ("updated", 2)] {
            app.update(glui_vm::Value::string(message))?;
            input.settle_headless(&mut app)?;
            assert_eq!(app.scene.nodes[index].id, a);
            assert_eq!(app.focused, Some(a));
            assert_eq!(input.selection(&app, a), Some((7, 6)));
            assert_eq!(input.ime.field, Some(a));
            assert!(app.painter.is_composing());
        }
        app.painter.clear_preedit();
        input.press(&mut app, "Ctrl+Z")?;
        assert_eq!(app.scene.node(a).unwrap().text, "unsaved");
    }
    Ok(())
}

#[test]
fn changed_keyed_subtree_keeps_focus_selection_and_undo_after_prepend_and_reorder() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = list_app(dir.path(), true, &["C", "B", "A"])?;
    let mut input = Input::headless();
    let row = app.scene.nodes[1].id;
    let a = app.scene.nodes[2].id;
    input.focus_headless(&mut app, Some(a))?;
    input.fill(&mut app, a, "same")?;
    input.press(&mut app, "Shift+ArrowLeft")?;
    assert_eq!(input.selection(&app, a), Some((4, 3)));
    app.painter.set_preedit(a, "文".into(), None);
    input.ime.field = Some(a);

    app.update(glui_vm::Value::string("move"))?;
    input.settle_headless(&mut app)?;
    assert_eq!(app.scene.nodes[5].id, row);
    assert_eq!(app.scene.nodes[6].id, a);
    assert_eq!(app.scene.nodes[6].text, "updated");
    assert_eq!(app.focused, Some(a));
    assert_eq!(input.selection(&app, a), Some((4, 3)));
    assert_eq!(input.ime.field, Some(a));
    assert!(!app.painter.is_composing());
    input.press(&mut app, "Ctrl+Z")?;
    assert_eq!(app.scene.node(a).unwrap().text, "unsaved");
    Ok(())
}

fn tab_after_unmount(key: &str, expected: usize) -> Result<()> {
    use glui_bytecode::{Function, Op};
    let dir = tempfile::tempdir()?;
    let mut package = list_package(true, &["A", "B", "popup", "C", "D"], &["A", "B", "C", "D"]);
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
    ]);
    let effects = crate::app::Effects::at(&package.namespace, dir.path())?;
    let mut app = App::new(package, None, 1, effects, "test", None)?;
    let mut input = Input::headless();
    let popup = app.scene.nodes[6].id;
    let target = app.scene.nodes[expected].id;
    input.focus_headless(&mut app, Some(popup))?;
    app.scene.nodes[6]
        .attrs
        .handlers
        .push(crate::app::events::Handler {
            name: "key_down".into(),
            capture: false,
            callback: app.vm.call(6, &[])?,
        });
    input.press(&mut app, key)?;
    assert!(app.scene.node(popup).is_none());
    assert_eq!(app.focused, Some(target));
    Ok(())
}

#[test]
fn tab_continues_after_focused_popup_unmounts() -> Result<()> {
    tab_after_unmount("Tab", 8)
}

#[test]
fn shift_tab_continues_after_focused_popup_unmounts() -> Result<()> {
    tab_after_unmount("Shift+Tab", 4)
}

#[test]
fn filtered_listener_ignores_unrelated_keys() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let mut input = Input::headless();
    let id = app.scene.nodes[1].id;
    input.focus_headless(&mut app, Some(id))?;
    for (event, capture) in [("key_down", true), ("key_repeat", false), ("key_up", false)] {
        app.scene.nodes[0].attrs.handlers = vec![crate::app::events::Handler {
            name: format!("{event}:ArrowLeft|Ctrl+Home"),
            capture,
            callback: app.vm.call(7, &[])?,
        }];
        let before = app.model.clone();
        assert!(!app.dispatch(id, event, "Home")?);
        assert!(!app.dispatch(id, event, "Shift+ArrowLeft")?);
        assert_eq!(app.model.text()?, before.text()?);
        for chord in ["ArrowLeft", "Ctrl+Home"] {
            assert!(app.dispatch(id, event, chord)?);
            assert_eq!(app.model.text()?, chord);
        }
    }
    app.scene.nodes[0].attrs.handlers[0].name = "key_down:ArrowLeft".into();
    input.press(&mut app, "Tab")?;
    assert_eq!(app.focused, Some(app.scene.nodes[2].id));
    assert_eq!(app.model.text()?, "Ctrl+Home");
    Ok(())
}

#[test]
fn filtered_slider_keeps_increment_actions() -> Result<()> {
    use crate::app::access::action_target;
    use accesskit::Action;

    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let id = app.scene.nodes[1].id;
    for (role, keys) in [
        ("slider", "ArrowLeft|ArrowRight|Home|End"),
        ("spinbutton", "ArrowUp|ArrowDown"),
    ] {
        let attrs = &mut app.scene.nodes[1].attrs;
        attrs.extra_mut().role = role.into();
        attrs.handlers = vec![crate::app::events::Handler {
            name: format!("key_down:{keys}"),
            capture: false,
            callback: app.vm.call(7, &[])?,
        }];
        assert!(action_target(&app, id, Action::Increment).is_some());
        assert!(action_target(&app, id, Action::Decrement).is_some());
    }
    Ok(())
}

fn roving_app(storage: &std::path::Path) -> Result<App> {
    use crate::app::budget::{Budget, retained_bytes};

    let mut app = editor_app(storage)?;
    let root = &mut app.scene.nodes[0];
    let mut budget = Budget::new(0, retained_bytes(root))?;
    root.attrs.set("roving", "true", &mut budget)?;
    app.scene.nodes[1].attrs.extra_mut().tab_index = 0;
    app.scene.nodes[2].attrs.extra_mut().tab_index = -1;
    Ok(app)
}

#[test]
fn roving_focus_follows_controlled_selection() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = roving_app(dir.path())?;
    let mut input = Input::headless();
    let first = app.scene.nodes[1].id;
    let second = app.scene.nodes[2].id;
    input.press(&mut app, "Tab")?;
    assert_eq!(app.focused, Some(first));
    app.scene.nodes[1].attrs.extra_mut().tab_index = -1;
    app.scene.nodes[2].attrs.extra_mut().tab_index = 0;
    input.settle_headless(&mut app)?;
    assert_eq!(app.focused, Some(second));
    assert_eq!(input.announced_focus, Some(second));

    // An explicit destination takes precedence over the new tab stop.
    let root = app.scene.nodes[0].id;
    app.scene.nodes[0].attrs.extra_mut().tab_index = -1;
    app.scene.nodes[1].attrs.extra_mut().tab_index = 0;
    app.scene.nodes[2].attrs.extra_mut().tab_index = -1;
    app.focused = Some(root);
    input.settle_headless(&mut app)?;
    assert_eq!(app.focused, Some(root));
    input.focus_headless(&mut app, Some(second))?;
    assert_eq!(app.focused, Some(second));
    Ok(())
}

#[test]
fn roving_group_does_not_autofocus_on_mount() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = roving_app(dir.path())?;
    let mut input = Input::headless();
    input.settle_headless(&mut app)?;
    assert_eq!(app.focused, None);
    input.press(&mut app, "Tab")?;
    input.focus_headless(&mut app, None)?;
    app.scene.nodes[1].attrs.extra_mut().tab_index = -1;
    app.scene.nodes[2].attrs.extra_mut().tab_index = 0;
    input.settle_headless(&mut app)?;
    assert_eq!(app.focused, None);
    Ok(())
}

#[test]
fn explicitly_prevented_tab_still_stops_traversal() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let mut input = Input::headless();
    let id = app.scene.nodes[1].id;
    input.focus_headless(&mut app, Some(id))?;
    app.scene.nodes[1]
        .attrs
        .handlers
        .push(crate::app::events::Handler {
            name: "key_down".into(),
            capture: false,
            callback: app.vm.call(7, &[])?,
        });
    input.press(&mut app, "Tab")?;
    assert_eq!(app.model.text()?, "Tab");
    assert_eq!(app.focused, Some(id));
    Ok(())
}

#[test]
fn stopped_keys_skip_defaults_but_release_still_bubbles() -> Result<()> {
    use crate::app::events::Handler;
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let mut input = Input::headless();
    let id = app.scene.nodes[1].id;
    input.focus_headless(&mut app, Some(id))?;
    let listener = app.vm.call(7, &[])?;
    let handler = |name: &str| Handler {
        name: name.into(),
        capture: false,
        callback: listener.clone(),
    };
    app.scene.nodes[0].attrs.handlers.push(handler("key_down"));
    input.press(&mut app, "Enter")?;
    assert_eq!(app.model.text()?, "Enter");
    app.scene.nodes[0].attrs.handlers = vec![handler("key_up")];
    input.press(&mut app, "Tab")?;
    assert_eq!(app.model.text()?, "Tab");
    assert_eq!(app.focused, Some(app.scene.nodes[2].id));

    app.scene.nodes[0].attrs.handlers = vec![handler("click")];
    for key in ["Enter", "Space"] {
        app.input(app.scene.nodes[2].id, std::rc::Rc::new("unchanged".into()))?;
        let child = &mut app.scene.nodes[1];
        child.kind = Kind::Column;
        child.input = None;
        child.click = None;
        child.attrs.extra_mut().tab_index = 0;
        input.focus_headless(&mut app, Some(id))?;
        input.press(&mut app, key)?;
        assert_eq!(app.model.text()?, "unchanged");
        app.scene.nodes[1].click = Some(glui_vm::Value::string("default"));
        app.scene.nodes[1].attrs.disabled = true;
        input.press(&mut app, key)?;
        assert_eq!(app.model.text()?, "unchanged");
        app.scene.nodes[1].attrs.disabled = false;
        input.focus_headless(&mut app, Some(id))?;
        input.press(&mut app, key)?;
        assert_ne!(app.model.text()?, "unchanged");
        assert_ne!(app.model.text()?, "default");
    }
    Ok(())
}

#[test]
#[ignore = "requires the editor package built by scripts/check-compiler.sh"]
fn compiled_editor_theme_preserves_editor() -> Result<()> {
    let bytes = std::fs::read(std::env::var_os("GLUI_EDITOR_FIXTURE").unwrap())?;
    let package = glui_bytecode::Package::decode(&bytes).map_err(anyhow::Error::msg)?;
    let dir = tempfile::tempdir()?;
    let effects = crate::app::Effects::at(&package.namespace, dir.path())?;
    let mut app = App::new(package, None, 1, effects, "test", None)?;
    let mut input = Input::headless();
    crate::app::smoke::settled(&mut app, &mut input, true)?;
    let named = |name| {
        app.scene
            .nodes
            .iter()
            .find(|n| n.attrs.id == name)
            .unwrap()
            .id
    };
    let (note, toggle) = (named("editor-body"), named("editor-theme"));
    input.focus_headless(&mut app, Some(note))?;
    input.fill(&mut app, note, "edited")?;
    input.press(&mut app, "Shift+ArrowLeft")?;
    input.ime.field = Some(note);
    app.painter.set_preedit(note, "文".into(), Some(3));
    let root = &app.scene.nodes[0];
    let (id, light) = (root.id, root.style.clone());
    let editor = std::ptr::from_ref(&input.editors[&note]);
    for dark in [true, false] {
        activate(&mut app, toggle, "click", "")?;
        input.settle_headless(&mut app)?;
        app.painter.prepare(&app.scene, app.size, 1.);
        assert_eq!(app.scene.nodes[0].id, id);
        assert_eq!(app.scene.nodes[0].style != light, dark);
        assert_eq!(app.focused, Some(note));
        assert_eq!(input.selection(&app, note), Some((6, 5)));
        assert_eq!(std::ptr::from_ref(&input.editors[&note]), editor);
        assert_eq!(input.ime.field, Some(note));
        assert!(app.painter.is_composing());
    }
    app.painter.clear_preedit();
    input.ime.field = None;
    input.press(&mut app, "Ctrl+Z")?;
    assert_eq!(app.scene.node(note).unwrap().text, "");
    Ok(())
}

#[test]
fn normalized_revision_clears_preedit_and_clamps_the_caret() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let mut input = Input::headless();
    let id = app.scene.nodes[1].id;
    input.focus_headless(&mut app, Some(id))?;
    app.painter.set_preedit(id, "文".into(), None);
    let editor = input.editors.get_mut(&id).unwrap();
    editor.fill(" e\u{301} ", Mode::Text);
    app.scene.nodes[1].text = "É".into();
    input.sync_editor(&mut app, id);
    assert_eq!(input.selection(&app, id), Some((2, 2)));
    assert!(!app.painter.is_composing());
    Ok(())
}

#[test]
fn selectable_rich_text_copies_without_editing() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let mut input = Input::headless();
    let view = &mut app.scene.nodes[1];
    view.kind = Kind::Text;
    view.input = None;
    view.click = None;
    view.attrs.selectable = true;
    view.text = "hello world".into();
    view.attrs.extra_mut().spans = "v1;2,b;4,i;5,u,@accent".into();
    let id = view.id;
    app.painter.invalidate(id);
    prepare_pointer(&mut app, None, true);
    let rect = app.painter.bounds_for(id).unwrap();
    let point = |byte| {
        let x = (rect.x0 as i32..rect.x1 as i32)
            .find(|&x| app.painter.text_position(id, x as f64, rect.center().y) == Some(byte))
            .unwrap();
        Position::new(x as f64, rect.center().y)
    };
    let (start, end, inside) = (point(0), point(5), point(2));
    let button = |input: &mut Input, app: &mut App, point, state| {
        input.pointer_button(app, None, MouseButton::Left, point, state, None)
    };
    button(&mut input, &mut app, start, ElementState::Pressed)?;
    input.pointer_move(&mut app, end, 1., None)?;
    button(&mut input, &mut app, end, ElementState::Released)?;
    assert_eq!(input.selection(&app, id), Some((0, 5)));
    input.press(&mut app, "Ctrl+C")?;
    assert!(matches!(&input.clipboard, keyboard::Backend::Memory(Some(s)) if s == "hello"));
    for _ in 0..2 {
        button(&mut input, &mut app, inside, ElementState::Pressed)?;
        button(&mut input, &mut app, inside, ElementState::Released)?;
    }
    assert_eq!(input.selection(&app, id), Some((0, 5)));
    input.press(&mut app, "Ctrl+A")?;
    for key in [
        "x",
        "Backspace",
        "Delete",
        "Ctrl+X",
        "Ctrl+V",
        "Ctrl+Z",
        "Enter",
    ] {
        input.press(&mut app, key)?;
        assert_eq!(input.selection(&app, id), Some((0, 11)));
    }
    assert!(!input.access_replace(&mut app, id, "changed")?);
    assert_eq!(app.scene.node(id).unwrap().text, "hello world");
    assert!(matches!(&input.clipboard, keyboard::Backend::Memory(Some(s)) if s == "hello"));
    Ok(())
}

#[derive(Default)]
struct TestHost(std::cell::RefCell<Vec<HostAction>>);
impl Host for TestHost {
    fn viewport(&self) -> Viewport {
        Viewport {
            size: (640, 480),
            scale: 1.0,
        }
    }
    fn emit(&self, action: HostAction) {
        self.0.borrow_mut().push(action)
    }
}

#[test]
fn host_edits_and_composition_share_selection_and_protect_passwords() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let mut input = Input::headless();
    let host = TestHost::default();
    let id = app.scene.nodes[1].id;
    input.access_focus(&mut app, id, &host)?;
    input.access_selection(&mut app, id, 0, 7)?;
    let copy = input.event(&mut app, &host, EditCommand::Copy.into())?;
    assert!(copy.prevent_default && !copy.changed);
    let paste = input.event(
        &mut app,
        &host,
        InputEvent::Edit(EditCommand::Paste("文".into())),
    )?;
    assert!(paste.changed && paste.prevent_default);
    input.event(
        &mut app,
        &host,
        InputEvent::Composition(CompositionEvent::Enabled),
    )?;
    input.event(
        &mut app,
        &host,
        InputEvent::Composition(CompositionEvent::Preedit("字".into(), Some((3, 3)))),
    )?;
    assert!(app.painter.is_composing());
    input.event(
        &mut app,
        &host,
        InputEvent::Composition(CompositionEvent::Commit("字".into())),
    )?;
    assert_eq!(app.model.text()?, "文字");
    input.event(
        &mut app,
        &host,
        InputEvent::Composition(CompositionEvent::DeleteSurrounding {
            before_bytes: 3,
            after_bytes: 0,
        }),
    )?;
    assert_eq!(app.model.text()?, "文");
    assert!(
        matches!(host.0.borrow().last(),Some(HostAction::SyncTextInput(TextInputState{surrounding:Some(s),..})) if s.text=="文" && s.caret==3)
    );
    host.0.borrow_mut().clear();
    app.scene.nodes[1].attrs.extra_mut().mode = "password".into();
    input.settle(&mut app, &host)?;
    assert!(matches!(
        host.0.borrow().as_slice(),
        [
            HostAction::DisableTextInput,
            HostAction::SyncTextInput(TextInputState {
                enable: Some(Mode::Password),
                surrounding: None,
                ..
            })
        ]
    ));
    input.press(&mut app, "Ctrl+A")?;
    input.event(&mut app, &host, EditCommand::Cut.into())?;
    assert_eq!(app.model.text()?, "文");
    assert!(matches!(&input.clipboard, keyboard::Backend::Memory(Some(s)) if s=="unsaved"));
    Ok(())
}

#[test]
fn ime_preedit_suppresses_application_key_down_and_repeat() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let mut input = Input::headless();
    let host = TestHost::default();
    let id = app.scene.nodes[1].id;
    input.access_focus(&mut app, id, &host)?;
    input.ime_event(&mut app, CompositionEvent::Enabled)?;
    input.ime_event(&mut app, CompositionEvent::Preedit("字".into(), None))?;
    for (name, repeat) in [("key_down", false), ("key_repeat", true)] {
        app.scene.nodes[1].attrs.handlers = vec![crate::app::events::Handler {
            name: name.into(),
            capture: false,
            callback: app.vm.call(7, &[])?,
        }];
        let event = KeyEvent {
            physical_key: KeyCode(1),
            logical_key: Key::Named("Enter"),
            key_without_modifiers: Key::Named("Enter"),
            location: Default::default(),
            text_with_all_modifiers: None,
            state: ElementState::Pressed,
            repeat,
            text: Some("\r"),
        };
        input.key(&mut app, Some(&host), &event)?;
        assert_eq!(app.model.text()?, "unsaved");
        assert!(app.painter.is_composing());
    }
    input.ime_event(&mut app, CompositionEvent::Commit("字".into()))?;
    assert_eq!(app.model.text()?, "unsaved字");
    assert!(!app.painter.is_composing());
    Ok(())
}

#[test]
fn ime_commit_does_not_activate_focused_button() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let mut input = Input::headless();
    let host = TestHost::default();
    let field = app.scene.nodes[1].id;
    input.access_focus(&mut app, field, &host)?;
    input.ime_event(&mut app, CompositionEvent::Enabled)?;
    input.ime_event(&mut app, CompositionEvent::Preedit("字".into(), None))?;
    // Focus changed before the host finished the previous field's composition.
    let button = &mut app.scene.nodes[2];
    button.kind = Kind::Column;
    button.input = None;
    button.click = Some(glui_vm::Value::string("clicked"));
    app.focused = Some(button.id);
    input.press(&mut app, "Enter")?;
    input.ime_event(&mut app, CompositionEvent::Commit("字".into()))?;
    assert_eq!(app.model.text()?, "unsaved");
    input.ime_event(&mut app, CompositionEvent::Disabled)?;
    input.press(&mut app, "Enter")?;
    assert_eq!(app.model.text()?, "clicked");
    Ok(())
}

#[test]
fn native_enter_submits_only_single_line_inputs() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let mut input = Input::headless();
    let enter = KeyEvent {
        physical_key: KeyCode(1),
        logical_key: Key::Named("Enter"),
        key_without_modifiers: Key::Named("Enter"),
        location: Default::default(),
        text_with_all_modifiers: None,
        state: ElementState::Pressed,
        repeat: false,
        text: Some("\r"),
    };
    for (index, expected) in [(2, "unsaved\n"), (1, "submitted")] {
        app.focused = Some(app.scene.nodes[index].id);
        input.settle_focus(&mut app, None)?;
        input.key(&mut app, None, &enter)?;
        assert_eq!(app.model.text()?, expected);
    }
    Ok(())
}

#[test]
fn smoke_edits_selection_history_and_semantic_focus() -> Result<()> {
    use crate::app::{Headless, smoke};
    let dir = tempfile::tempdir()?;
    let app = editor_app(dir.path())?;
    let script = dir.path().join("edit.smoke");
    std::fs::write(
        &script,
        r#"input_at body | é
key body | x
selection body | 3..3
key body | Shift+ArrowLeft
selection body | 3..2
key body | Enter
a11y_focused MultilineTextInput | Body | value=é\n
key body | Ctrl+Z
selection body | 3..2
a11y MultilineTextInput | Body | value=éx | disabled=false
key body | Ctrl+Shift+z
key body | Backspace
a11y_focused MultilineTextInput | Body | value=é
key body | Shift+Tab
a11y_focused TextInput | Title
key title | Enter
a11y TextInput | Title | value=submitted
key title | Tab
focused body
key body | Ctrl+a
key body | Ctrl+x
key body | Ctrl+v
a11y_focused MultilineTextInput | Body | value=submitted
"#,
    )?;
    smoke::run(app, None, dir.path(), Headless::Smoke(Some(&script)))
}

fn scroll_app(storage: &std::path::Path, stop: bool) -> Result<App> {
    use glui_bytecode::{Content, Function, Op, Package, Program, Site, Style, Template};
    let site = |parent, style| Site {
        parent,
        content: Content::Element {
            kind: Kind::Column,
            style,
            text: String::new(),
            placeholder: String::new(),
            binding: None,
            click: None,
            input: None,
        },
        modifiers: vec![],
    };
    let mut pane = Style::default();
    let mut child = Style::default();
    pane.property(Default::default(), "overflow", [2, 0, 0, 0])
        .unwrap();
    pane.property(Default::default(), "start", [0; 4]).unwrap();
    child
        .property(Default::default(), "height", [200, 0, 0, 0])
        .unwrap();
    child
        .property(Default::default(), "width", [100, 0, 0, 0])
        .unwrap();
    let package = Package {
        namespace: "scroll".into(),
        permissions: vec![],
        symbols: Default::default(),
        assets: Default::default(),
        window: glui_bytecode::Window {
            title: String::new(),
            width: 100,
            height: 100,
        },
        template: Template {
            keyframes: vec![],
            subs: vec![glui_bytecode::SubTemplate {
                params: 0,
                sites: vec![site(None, 0), site(Some(0), 1)],
            }],
            styles: vec![pane, child],
        },
        program: Program {
            functions: vec![
                Function {
                    name: "init".into(),
                    arity: 0,
                    registers: 1,
                    code: vec![Op::Int(0, 0), Op::Return(0)],
                    locations: vec![],
                },
                Function {
                    name: "update".into(),
                    arity: 2,
                    registers: 2,
                    code: vec![Op::Return(1)],
                    locations: vec![],
                },
                Function {
                    name: "wheel".into(),
                    arity: 1,
                    registers: 3,
                    code: vec![
                        Op::Bool(1, stop),
                        Op::MakeVariant(2, 0, vec![0, 1]),
                        Op::Return(2),
                    ],
                    locations: vec![],
                },
                Function {
                    name: "listener".into(),
                    arity: 0,
                    registers: 1,
                    code: vec![Op::Closure(0, 2, vec![]), Op::Return(0)],
                    locations: vec![],
                },
            ],
            init: 0,
            update: 1,
            slots: vec![],
            effects: false,
            subscriptions: None,
            model_schema: String::new(),
        },
    };
    let effects = crate::app::Effects::at("scroll", storage)?;
    App::new(package, None, 1, effects, "test", None)
}

fn wheel_app(storage: &std::path::Path, stop: bool) -> Result<(App, Input)> {
    let mut app = scroll_app(storage, stop)?;
    let handler = crate::app::events::Handler {
        name: "wheel".into(),
        capture: false,
        callback: app.vm.call(3, &[])?,
    };
    app.scene.nodes[1].attrs.handlers.push(handler);
    prepare_pointer(&mut app, None, true);
    let mut input = Input::headless();
    input.hit_hover(&mut app, Some(Position::new(20., 20.)));
    Ok((app, input))
}

fn pixels(x: f64, y: f64) -> WheelDelta {
    WheelDelta::PixelDelta(Position::new(-x, -y))
}

#[test]
fn declined_wheel_at_scroll_boundary_changes_model_without_preventing_default() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut app, mut input) = wheel_app(dir.path(), false)?;
    let outcome = input.wheel(&mut app, pixels(0., -2.), WheelPhase::Started, 1.)?;
    assert_eq!(app.model.text()?, "0,-2");
    assert!(outcome.changed);
    assert!(!outcome.consumed && !outcome.prevent_default);
    Ok(())
}

#[test]
fn wheel_tracks_logical_pixels_and_lines_across_dpi() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let (mut app, mut input) = wheel_app(dir.path(), true)?;
        let mut sum = 0;
        for _ in 0..576 {
            let delta = pixels(0., (800. / 576.) * scale);
            assert!(
                input
                    .wheel(&mut app, delta, WheelPhase::Moved, scale)?
                    .changed
            );
            let payload = app.model.text()?;
            sum += payload.strip_prefix("0,").unwrap().parse::<i64>()?;
        }
        assert!((sum - 800).abs() <= 1);
        assert!((0.99..=1.01).contains(&(sum as f64 / 800.)));
        let lines = WheelDelta::LineDelta(-0.5, 1.);
        input.wheel(&mut app, lines, WheelPhase::Moved, scale)?;
        assert_eq!(app.model.text()?, "20,-40");
    }
    Ok(())
}

#[test]
fn wheel_microsteps_skip_empty_messages_and_bubble_only_if_declined() -> Result<()> {
    let dir = tempfile::tempdir()?;
    for stop in [true, false] {
        let (mut app, mut input) = wheel_app(dir.path(), stop)?;
        let mut messages = 0;
        for _ in 0..40 {
            let changed = input.wheel(&mut app, pixels(0., 0.25), WheelPhase::Moved, 1.)?;
            assert!(changed.consumed && changed.prevent_default);
            if stop && changed.changed {
                messages += 1;
            }
            if let Ok(payload) = app.model.text() {
                assert_eq!(payload, "0,1");
            }
        }
        let offset = |app: &App| app.painter.access_scroll(1).unwrap().0.y;
        if stop {
            assert_eq!(messages, 10);
            assert_eq!(offset(&app), 0.);
        } else {
            assert_eq!(offset(&app), 10.);
            input.wheel(&mut app, pixels(0., 1.375), WheelPhase::Moved, 1.)?;
            assert_eq!(offset(&app), 11.375);
        }
    }
    Ok(())
}

#[test]
fn wheel_resets_on_gesture_boundaries_blur_invalid_input_and_unmount() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut app, mut input) = wheel_app(dir.path(), true)?;
    let step = |input: &mut Input, app: &mut App| {
        input
            .wheel(app, pixels(0., 0.375), WheelPhase::Moved, 1.)
            .map(|o| o.changed)
    };
    for phase in [WheelPhase::Ended, WheelPhase::Cancelled] {
        assert!(!step(&mut input, &mut app)?);
        assert!(!input.wheel(&mut app, pixels(0., 0.), phase, 1.)?.changed);
    }
    assert!(!step(&mut input, &mut app)?);
    input.cancel_pointer(&mut app, 1.)?;
    assert!(!step(&mut input, &mut app)?);
    for invalid in [f64::NAN, f64::INFINITY] {
        assert!(
            !input
                .wheel(&mut app, pixels(invalid, 1.), WheelPhase::Moved, 1.)?
                .changed
        );
        assert!(!step(&mut input, &mut app)?);
    }
    let id = app.scene.nodes[1].id;
    let index = app.scene.index.remove(&id).unwrap();
    input.pointer.prune(&app.scene);
    app.scene.index.insert(id, index);
    assert!(!step(&mut input, &mut app)?);
    let handlers = std::mem::take(&mut app.scene.nodes[1].attrs.handlers);
    app.scene.nodes[0].attrs.handlers = handlers;
    assert!(!step(&mut input, &mut app)?);
    assert!(step(&mut input, &mut app)?);
    assert_eq!(app.model.text()?, "0,1");
    Ok(())
}

#[test]
fn wheel_reversal_discards_only_the_reversing_axis() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let (mut app, mut input) = wheel_app(dir.path(), true)?;
    assert!(
        !input
            .wheel(&mut app, pixels(0.4, 0.4), WheelPhase::Started, 1.)?
            .changed
    );
    input.wheel(&mut app, pixels(-0.7, 0.4), WheelPhase::Moved, 1.)?;
    assert_eq!(app.model.text()?, "-1,1");
    input.wheel(&mut app, pixels(-0.7, -0.7), WheelPhase::Ended, 1.)?;
    assert_eq!(app.model.text()?, "0,-1");
    Ok(())
}

#[test]
fn scrollbar_capture_keeps_focus_and_never_activates_the_child() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut app = scroll_app(dir.path(), false)?;
    app.scene.nodes[1].click = Some(glui_vm::Value::Int(1));
    app.focused = Some(1);
    prepare_pointer(&mut app, None, true);
    let mut input = Input::default();
    let point = |y| Position::new(95., y);
    let button = |input: &mut Input, app: &mut App, y, state| {
        input.pointer_button(app, None, MouseButton::Left, point(y), state, None)
    };
    let offset = |app: &App| app.painter.access_scroll(1).unwrap().0.y;
    assert_eq!(app.painter.hit_node(95., 10.), Some(2));
    button(&mut input, &mut app, 10., ElementState::Pressed)?;
    assert!(input.pointer.pressed.is_empty());
    assert_eq!(offset(&app), 0.);
    input.pointer_move(&mut app, point(33.5), 1., None)?;
    assert_eq!(offset(&app), 50.);
    app.scene.nodes[0].attrs.id = "pane".into();
    crate::app::smoke::semantic(&app, &input, "scroll_pos", "pane | 0,50")?;
    assert!(crate::app::smoke::semantic(&app, &input, "scroll_pos", "pane | 0,0").is_err());
    button(&mut input, &mut app, 33.5, ElementState::Released)?;
    assert!(input.scrollbar_drag.is_none());
    button(&mut input, &mut app, 90., ElementState::Pressed)?;
    assert_eq!(offset(&app), 100.);
    input.pointer_move(&mut app, Position::new(20., 50.), 1., None)?;
    assert_eq!(offset(&app), 50.);
    input.cancel_pointer(&mut app, 1.)?;
    input.pointer_move(&mut app, point(10.), 1., None)?;
    assert_eq!(offset(&app), 50.);
    button(&mut input, &mut app, 10., ElementState::Pressed)?;
    button(&mut input, &mut app, 10., ElementState::Released)?;
    assert_eq!(offset(&app), 0.);
    assert_eq!(app.focused, Some(1));
    assert_eq!(app.model.int()?, 0);
    Ok(())
}

#[test]
fn ime_context_keeps_multibyte_reversed_selection_in_a_bounded_excerpt() {
    let world = "文".repeat(1700);
    let text = format!("{world}你好{world}");
    let ime = ime_context(&text, world.len() + "你好".len(), world.len());
    assert_eq!(&ime.text[ime.caret..ime.anchor], "你好");
    assert!(ime.text.len() < 4000);
    assert!(ime.text.starts_with('文') && ime.text.ends_with('文'));
}
