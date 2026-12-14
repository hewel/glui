use winit::event::{ElementState, MouseButton};
use winit::window::ImeSurroundingText;

use super::super::pointer::Position;
use super::ime::ime_context;
use super::*;

#[test]
fn scrollbar_capture_keeps_focus_and_never_activates_the_child() -> Result<()> {
    use gleam_ui_bytecode::{Content, Function, Op, Package, Program, Site, Style, Template};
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
        window: gleam_ui_bytecode::Window {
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
    app.scene.nodes[1].click = Some(gleam_ui_vm::Value::Int(1));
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
