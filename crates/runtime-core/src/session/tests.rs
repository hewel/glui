use super::*;
use crate::{
    EditCommand, ElementState, Key, KeyCode, KeyEvent, Modifiers, app::input::editor_package,
};
use glui_bytecode::{AttrSource, Content, Function, Kind, Modifier, Op, Slot, SlotKind};

const VIEW: Viewport = Viewport {
    size: (320, 160),
    scale: 2.,
};

fn editor(password: bool) -> Package {
    let mut package = editor_package();
    package.program.functions.push(Function {
        name: "on_input".into(),
        arity: 1,
        registers: 1,
        code: vec![Op::Closure(0, 3, vec![]), Op::Return(0)],
        locations: vec![],
    });
    package.program.slots.extend([3, 3, 4].map(|function| Slot {
        function,
        reads: None,
        owner: 0,
        inputs: vec![],
        kind: SlotKind::Binding,
    }));
    let content = Content::Element {
        kind: Kind::Input,
        style: 0,
        text: String::new(),
        placeholder: String::new(),
        binding: Some(0),
        click: Some(1),
        input: Some(2),
    };
    let mut modifiers = Vec::new();
    if password {
        modifiers.push(Modifier::Attr(AttrSource::Static {
            key: "mode".into(),
            value: "password".into(),
        }));
    }
    package.template.subs[0].sites.push(glui_bytecode::Site {
        parent: Some(0),
        content,
        modifiers,
    });
    package
}

fn press(key: Key<'_>) -> InputEvent<'_> {
    InputEvent::KeyboardInput(KeyEvent {
        physical_key: KeyCode(1),
        logical_key: key,
        key_without_modifiers: key,
        text: None,
        state: ElementState::Pressed,
        repeat: false,
    })
}

#[test]
fn host_selection_and_cut_respect_passwords() -> Result<()> {
    for password in [false, true] {
        let mut session = Session::new(editor(password), VIEW)?;
        session.handle(press(Key::Named("Tab")))?;
        session.handle(InputEvent::ModifiersChanged(Modifiers {
            control: true,
            ..Default::default()
        }))?;
        session.handle(press(Key::Character("a")))?;
        assert_eq!(session.selected_text(), (!password).then_some("unsaved"));
        let cut = session.handle(EditCommand::Cut.into())?;
        assert_eq!(cut.changed, !password);
        assert_eq!(
            session.app.model.text()?,
            if password { "unsaved" } else { "" }
        );
    }
    Ok(())
}

#[test]
fn late_fonts_repaint_a_settled_session_and_both_targets_agree() -> Result<()> {
    use anyrender::ImageRenderer;
    use anyrender_vello_cpu::VelloCpuImageRenderer;
    let mut session = Session::new(editor(false), VIEW)?;
    assert!(session.drain_actions().iter().any(
        |action| matches!(action,HostAction::Window{name,data} if name=="title" && data=="unsaved")
    ));
    let mut list = PaintList::default();
    session.prepare_frame()?.record_into(&mut list);
    assert!(!session.pump(Instant::now())?.redraw);
    let bytes = include_bytes!("../../../../examples/priv/assets/glui-grid.ttf");
    assert_eq!(
        session.register_fonts([peniko::Blob::new(Arc::new(bytes.to_vec()))]),
        1
    );
    assert!(session.wake_plan(Instant::now()).redraw);
    let frame = session.prepare_frame()?;
    let mut renderer = VelloCpuImageRenderer::new(frame.size.0, frame.size.1);
    let (mut direct, mut recorded) = (Vec::new(), Vec::new());
    renderer.render_to_vec(|scene| frame.paint_into(scene), &mut direct);
    renderer.reset();
    frame.record_into(&mut list);
    assert!(list.census().runs > 0);
    renderer.render_to_vec(|scene| list.lower_to(scene), &mut recorded);
    assert!(direct == recorded);
    Ok(())
}
