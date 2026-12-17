use super::*;
mod interactive;
mod surfaces;
use crate::{
    EditCommand, ElementState, Key, KeyCode, KeyEvent, Modifiers, app::input::editor_package,
};
use glui_bytecode::{AttrSource, Content, Function, Kind, Modifier, Op, Slot, SlotKind};

#[test]
fn static_clip_zero_is_package_local_and_loops_are_not_finite() -> Result<()> {
    use glui_bytecode::{
        ClipRef, KeyValueSpec, KeyframeClip, KeyframeStep, PlaybackSpec, StyleValue, TimingSpec,
    };
    let load = |angle, duration| {
        let mut p = editor_package();
        p.template.keyframes.push(KeyframeClip {
            initial: vec![KeyValueSpec::Rotate(angle)],
            steps: vec![KeyframeStep {
                timing: TimingSpec::Spring(duration),
                values: vec![KeyValueSpec::Rotate(360)],
            }],
        });
        p.template.styles[0].push(
            Default::default(),
            StyleValue::Animation(ClipRef::Static(0), PlaybackSpec::DecorativeLoop),
        );
        Session::new(p, VIEW)
    };
    assert!(load(0, 0).is_err());
    let mut a = load(0, 100)?;
    let b = load(90, 100)?;
    assert!(a.app.scene.nodes[0].style != b.app.scene.nodes[0].style);
    a.prepare_frame()?;
    a.tick_clock(Duration::from_millis(350))?;
    assert!(a.app.is_animating() && !a.app.has_finite_motion());
    a.app.set_system_reduced_motion(true);
    assert!(!a.app.is_animating());
    a.app.set_system_reduced_motion(false);
    assert!(a.app.is_animating() && !a.app.has_finite_motion());
    Ok(())
}

const VIEW: Viewport = Viewport {
    size: (320, 160),
    scale: 2.,
};

#[test]
fn runtime_motion_and_delayed_wakes_do_not_subscribe_gleam() -> Result<()> {
    let mut session = Session::new(editor_package(), VIEW)?;
    session.drain_actions();
    let start = Instant::now();
    session.app.rebase_clock(start);
    session.prepare_frame()?;
    assert_eq!(session.wake_plan(start), WakePlan::default());
    let revision = session.app.scene_revision;
    set_opacity_target(&mut session, 50, 500)?;
    let due = start + Duration::from_millis(500);
    for ms in [0, 250, 499] {
        let now = start + Duration::from_millis(ms);
        assert_eq!(
            session.pump(now)?,
            WakePlan {
                deadline: Some(due),
                ..Default::default()
            }
        );
        assert!(!session.frame(now)?);
    }
    let profile = crate::app::FrameProfile::enabled();
    session.app.painter.set_profile(profile.clone());
    for _ in 0..2 {
        assert_eq!(
            session.pump(due)?,
            WakePlan {
                redraw: true,
                ..Default::default()
            }
        );
    }
    assert_eq!(profile.take().animation_deadline_wakes, 1);
    session.advance_frame(due)?;
    assert_eq!(
        session.wake_plan(due),
        WakePlan {
            is_animating: true,
            ..Default::default()
        }
    );
    let frozen = session.app.clock.resolve_at_frame_time();
    session.prepare_frame()?;
    session.prepare_frame()?;
    assert_eq!(session.app.clock.resolve_at_frame_time(), frozen);
    profile.take();
    session.advance_frame(due + Duration::from_millis(75))?;
    let c = profile.take();
    assert_eq!(c.animation_tracks_sampled, 1);
    assert_eq!(c.presentation_paint_updates, 1);
    assert_eq!(
        (
            c.taffy_solves,
            c.styles_written,
            c.explicit_dirty_marks,
            c.styles_decoded,
            c.nodes_styled,
            c.text_measured,
            c.text_shaped
        ),
        (0, 0, 0, 0, 0, 0, 0)
    );
    assert_eq!(c.us(crate::app::Stage::Update), 0);
    let end = due + Duration::from_millis(150);
    session.advance_frame(end)?;
    assert_eq!(session.wake_plan(end), WakePlan::default());
    assert_eq!(profile.take().animation_completed, 1);
    assert_eq!(session.app.scene_revision, revision);
    assert_eq!(session.app.model.text()?, "unsaved");
    Ok(())
}

fn set_opacity_target(session: &mut Session, opacity: i64, delay: u32) -> Result<()> {
    use glui_bytecode::{
        EasingSpec, MotionProperty::Opacity, Style, StyleRule, StyleValue, TimingSpec,
    };
    let mut style = Style::default();
    let rule = StyleRule::default();
    style.property(rule, "opacity", [opacity, 0, 0, 0]).unwrap();
    style.push(
        rule,
        StyleValue::Transition(Opacity, TimingSpec::Tween(150, EasingSpec::Linear)),
    );
    style.push(rule, StyleValue::TransitionDelay(Opacity, delay));
    let root = &mut session.app.scene.nodes[0];
    root.style = style.into();
    session.app.painter.mark_changed(root.id, false);
    session.prepare_frame()?;
    Ok(())
}

#[test]
fn reduced_motion_cancels_running_and_delayed_transitions() -> Result<()> {
    let mut session = Session::new(editor_package(), VIEW)?;
    session.prepare_frame()?;
    let profile = crate::app::FrameProfile::enabled();
    session.app.painter.set_profile(profile.clone());
    set_opacity_target(&mut session, 20, 0)?;
    session.tick_clock(Duration::from_millis(75))?;
    assert!(session.app.is_animating());
    session.app.set_system_reduced_motion(true);
    assert!(!session.app.is_animating());
    let mut list = PaintList::default();
    session.prepare_frame()?.record_into(&mut list);
    assert!(list.items.iter().any(|item| matches!(
        item,
        crate::app::paint::list::PaintItem::PushOpacity { alpha: 0.2, .. }
    )));
    session.app.set_system_reduced_motion(false);
    set_opacity_target(&mut session, 80, 500)?;
    assert!(session.app.has_pending_animation());
    session.app.set_system_reduced_motion(true);
    assert_eq!(session.app.animation_deadline(Instant::now()), None);
    assert!(!session.app.has_pending_animation());
    assert_eq!(profile.take().animation_tracks_cancelled, 2);
    Ok(())
}

#[test]
fn replay_and_occlusion_must_both_end_before_frames_resume() -> Result<()> {
    let mut package = editor_package();
    package.program.functions[2].code = vec![
        Op::Closure(1, 3, vec![]),
        Op::MakeVariant(2, glui_bytecode::abi::Subscription::Frame as u16, vec![1]),
        Op::Return(2),
    ];
    let mut session = Session::new(package, VIEW)?;
    session.drain_actions();
    session.app.enable_tools();
    // Keep real DevTools timestamps behind the synthetic frame.
    let start = Instant::now() + Duration::from_secs(60);
    session.app.rebase_clock(start);
    let step = Duration::from_millis(16);
    session.advance_frame(start + step)?;
    assert_eq!(session.app.model.int()?, 16);
    let plan = session.wake_plan(start + step);
    assert!(plan.wants_frame && !plan.is_animating && plan.deadline.is_none());
    session.app.rewind(1)?;
    assert!(session.app.clock.paused());
    session.pause_clock(start + step);
    session.app.resume_live()?;
    let later = start + Duration::from_secs(60);
    assert!(!session.frame(later)?);
    session.resume_clock(later);
    session.frame(later + step)?;
    assert_eq!(session.app.model.int()?, 32);
    Ok(())
}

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
        location: Default::default(),
        text_with_all_modifiers: None,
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
        assert_eq!(
            session.selected_text().as_deref(),
            (!password).then_some("unsaved")
        );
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

#[test]
fn drag_and_shift_click_select_and_copy_across_selectable_blocks() -> Result<()> {
    use crate::app::{
        NodeId, Scene,
        input::{Clipboard, state::Position},
        paint::fixtures::node,
    };
    use crate::{MouseButton, PointerKind};
    use std::cell::RefCell;

    struct MemoryClipboard(std::rc::Rc<RefCell<Option<String>>>);
    impl Clipboard for MemoryClipboard {
        fn read(&mut self) -> Option<String> {
            self.0.borrow().clone()
        }
        fn write(&mut self, text: String) -> bool {
            *self.0.borrow_mut() = Some(text);
            true
        }
    }

    let mut session = Session::new(
        editor_package(),
        Viewport {
            size: (400, 260),
            scale: 1.0,
        },
    )?;
    let copied = std::rc::Rc::new(RefCell::new(None));
    session.input = crate::app::input::Input::new(Box::new(MemoryClipboard(copied.clone())), false);
    session.input.active = true;

    let text_node = |id: NodeId, parent: usize, content: &str, selectable: bool| {
        let mut n = node(
            id,
            Kind::Text,
            Some(parent),
            &[("text_size", 14), ("height", 24)],
        );
        n.text = content.into();
        n.attrs.selectable = selectable;
        n
    };
    session.app.scene = Scene {
        nodes: vec![
            node(
                1,
                Kind::Column,
                None,
                &[("padding", 16), ("gap", 8), ("cross", 1)],
            ),
            text_node(2, 0, "Markdown preview", true),
            text_node(3, 0, "Try bold, emphasis or inline code.", true),
            node(4, Kind::Row, Some(0), &[("gap", 6), ("cross", 2)]),
            text_node(5, 3, "•", false),
            text_node(6, 3, "Edit the source", true),
            node(7, Kind::Row, Some(0), &[("gap", 6), ("cross", 2)]),
            text_node(8, 6, "•", false),
            text_node(9, 6, "See the result", true),
        ],
        ..Default::default()
    };
    session.app.scene.reindex();
    session.app.painter.structure_changed(&session.app.scene);
    session.prepare_frame()?;

    let center_of = |session: &Session, id: NodeId| {
        let r = session.app.painter.visible_rect(id).unwrap();
        Position::new((r.x0 + r.x1) * 0.5, (r.y0 + r.y1) * 0.5)
    };
    let start = center_of(&session, 3);
    let end = center_of(&session, 9);

    session.handle(InputEvent::PointerMoved {
        position: start,
        kind: PointerKind::Mouse,
    })?;
    session.handle(InputEvent::PointerButton {
        button: MouseButton::Left,
        state: ElementState::Pressed,
        position: start,
        kind: PointerKind::Mouse,
    })?;
    session.handle(InputEvent::PointerMoved {
        position: end,
        kind: PointerKind::Mouse,
    })?;
    session.handle(InputEvent::PointerButton {
        button: MouseButton::Left,
        state: ElementState::Released,
        position: end,
        kind: PointerKind::Mouse,
    })?;

    let selected = session
        .selected_text()
        .expect("cross-block selection")
        .into_owned();
    assert!(selected.contains("Edit the source"), "{selected:?}");
    assert!(selected.contains('\n'), "{selected:?}");
    assert!(
        !selected.contains('•'),
        "unselectable bullets skipped: {selected:?}"
    );
    assert!(session.app.painter.access_selection(3).is_some());
    assert!(session.app.painter.access_selection(6).is_some());
    assert!(session.app.painter.access_selection(9).is_some());
    assert!(session.app.painter.access_selection(5).is_none());

    let copy = session.handle(EditCommand::Copy.into())?;
    assert!(copy.consumed);
    assert_eq!(copied.borrow().as_deref(), Some(selected.as_str()));

    let mut list = PaintList::default();
    session.prepare_frame()?.record_into(&mut list);
    assert!(
        list.census().rounded >= 3,
        "expected rounded highlight across all 3 selected blocks: {:?}",
        list.census()
    );

    // Shift+Click upward onto the heading extends range backward to heading.
    let top = center_of(&session, 2);
    session.handle(InputEvent::ModifiersChanged(Modifiers {
        shift: true,
        ..Default::default()
    }))?;
    session.handle(InputEvent::PointerMoved {
        position: top,
        kind: PointerKind::Mouse,
    })?;
    session.handle(InputEvent::PointerButton {
        button: MouseButton::Left,
        state: ElementState::Pressed,
        position: top,
        kind: PointerKind::Mouse,
    })?;
    let upward = session
        .selected_text()
        .expect("upward shift-click range")
        .into_owned();
    assert!(upward.contains("preview"), "{upward:?}");
    assert!(upward.contains("Try"), "{upward:?}");
    assert!(session.app.painter.access_selection(2).is_some());

    // Plain click clears the cross-block range.
    session.handle(InputEvent::ModifiersChanged(Modifiers::default()))?;
    session.handle(InputEvent::PointerButton {
        button: MouseButton::Left,
        state: ElementState::Pressed,
        position: top,
        kind: PointerKind::Mouse,
    })?;
    assert!(session.input.text_selection.is_none());
    assert!(session.app.painter.access_selection(3).is_none());
    Ok(())
}
