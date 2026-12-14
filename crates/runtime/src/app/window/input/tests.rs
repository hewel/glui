use winit::event::{ElementState, MouseButton};
use winit::window::ImeSurroundingText;

use super::super::pointer::Position;
use super::ime::ime_context;
use super::*;

fn editor_app(storage: &std::path::Path) -> Result<App> {
    use glui_bytecode::{Content, Function, Op, Site, Slot};
    let mut package = super::super::tests::editor_package();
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
        }));
        package.template.sites.push(Site {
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
        });
    }
    let effects = crate::app::Effects::at(&package.namespace, storage)?;
    let mut app = App::new(package, None, 1, effects, "test")?;
    app.scene.nodes[1].attrs.id = "title".into();
    app.scene.nodes[1].attrs.label = "Title".into();
    app.scene.nodes[2].attrs.id = "body".into();
    app.scene.nodes[2].attrs.label = "Body".into();
    app.scene.nodes[2].attrs.mode = "multiline".into();
    Ok(app)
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
        app.input(app.scene.nodes[2].id, "unchanged".into())?;
        let child = &mut app.scene.nodes[1];
        child.kind = Kind::Column;
        child.input = None;
        child.click = None;
        child.attrs.tab_index = 0;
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
fn native_enter_submits_only_single_line_inputs() -> Result<()> {
    use winit::event::KeyEvent;
    use winit::keyboard::{KeyCode, KeyLocation, NamedKey};
    let dir = tempfile::tempdir()?;
    let mut app = editor_app(dir.path())?;
    let mut input = Input {
        active: true,
        ..Input::default()
    };
    let enter = KeyEvent {
        physical_key: KeyCode::Enter.into(),
        logical_key: NamedKey::Enter.into(),
        key_without_modifiers: NamedKey::Enter.into(),
        location: KeyLocation::Standard,
        state: ElementState::Pressed,
        repeat: false,
        text: Some("\r".into()),
        text_with_all_modifiers: Some("\r".into()),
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

#[test]
fn scrollbar_capture_keeps_focus_and_never_activates_the_child() -> Result<()> {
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
            sites: vec![site(None, 0), site(Some(0), 1)],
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
            ],
            init: 0,
            update: 1,
            slots: vec![],
            effects: false,
            subscriptions: None,
            model_schema: String::new(),
        },
    };
    let dir = tempfile::tempdir()?;
    let effects = crate::app::Effects::at("scroll", dir.path())?;
    let mut app = App::new(package, None, 1, effects, "test")?;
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
    assert_eq!(&ime.text()[ime.cursor()..ime.anchor()], "你好");
    assert!(ime.text().len() < ImeSurroundingText::MAX_TEXT_BYTES);
    assert!(ime.text().starts_with('文') && ime.text().ends_with('文'));
}
