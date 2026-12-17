use super::*;
use crate::{
    CompositionEvent as Ime, DevBindings, WheelDelta,
    app::input::surface_fixture::{Probe, surface_package},
    surface::*,
};
use glui_vm::Value;

mod budgets;

fn start(mut p: Package) -> Result<(Session, Probe)> {
    let probe = Probe::default();
    probe.0.lock().unwrap().interactive = true;
    p.template.styles[1]
        .property(Default::default(), "translate", [10, 0, 0, 0])
        .unwrap();
    let mut s = Session::stage_with_surfaces(p, VIEW, probe.catalog())?;
    s.activate()?;
    s.prepare_frame()?;
    s.drain_actions();
    s.handle(press(Key::Named("Tab")))?;
    Ok((s, probe))
}
fn key(state: ElementState, repeat: bool) -> InputEvent<'static> {
    InputEvent::KeyboardInput(KeyEvent {
        physical_key: KeyCode(7),
        logical_key: Key::Character("c"),
        key_without_modifiers: Key::Character("c"),
        location: KeyLocation::Unknown,
        text_with_all_modifiers: None,
        text: Some("c"),
        repeat,
        state,
    })
}
#[test]
fn disabled_dev_keys_reach_surface_but_escape_exits_replay_and_diagnostics() -> Result<()> {
    let (mut s, probe) = start(surface_package())?;
    s.app.enable_tools();
    s.app.set_dev_bindings(DevBindings::Disabled);
    for key in ["F6", "F7", "F8", "F9", "F10", "F11", "F12"] {
        s.input.press(&mut s.app, key)?;
        assert_eq!(
            std::mem::take(&mut probe.0.lock().unwrap().keys),
            [(key.into(), true, false), (key.into(), false, false)]
        );
    }
    s.app.compiler_error(anyhow::anyhow!("bad build"));
    s.input.press(&mut s.app, "Shift+Escape")?;
    assert!(s.app.debug_key("Escape")?);
    assert!(!s.app.debug_key("Escape")?);

    s.app.set_dev_bindings(DevBindings::Default);
    s.app.update(Value::string("live"))?;
    s.input.press(&mut s.app, "F7")?;
    s.input.press(&mut s.app, "F10")?;
    assert!(s.app.tools.paused() && s.app.tools.inspecting_hover() && s.app.show_damage());
    s.app.set_dev_bindings(DevBindings::Disabled);
    s.input.press(&mut s.app, "Escape")?;
    assert!(!s.app.tools.paused() && !s.app.tools.inspecting_hover() && !s.app.show_damage());
    assert_eq!(s.app.model.text()?, "live");
    Ok(())
}

#[test]
fn dev_chords_require_exact_modifiers() -> Result<()> {
    let (mut s, probe) = start(surface_package())?;
    s.app.enable_tools();
    s.app.record("second".into(), Duration::ZERO);
    s.app.set_dev_bindings(DevBindings::Modified(Modifiers {
        control: true,
        alt: true,
        ..Default::default()
    }));
    for chord in [
        "F10",
        "F12",
        "Ctrl+F12",
        "Ctrl+Alt+Meta+F10",
        "Ctrl+Shift+Alt+F12",
    ] {
        s.input.press(&mut s.app, chord)?;
        assert!(!s.app.tools.inspecting_hover() && !s.app.tools.paused());
    }
    let keys = std::mem::take(&mut probe.0.lock().unwrap().keys);
    assert_eq!(
        keys.iter()
            .filter(|k| k.1)
            .map(|k| k.0.as_str())
            .collect::<Vec<_>>(),
        ["F10", "F12", "F12", "F10", "F12"]
    );
    s.input.press(&mut s.app, "Ctrl+Alt+F12")?;
    assert!(s.app.tools.inspecting_hover());
    s.input.press(&mut s.app, "Ctrl+Alt+F10")?;
    assert!(s.app.tools.paused());
    assert!(probe.0.lock().unwrap().keys.is_empty());
    s.input.press(&mut s.app, "Escape")?;
    s.app
        .set_dev_bindings(DevBindings::Modified(Modifiers::default()));
    s.input.press(&mut s.app, "F12")?;
    assert!(s.app.tools.inspecting_hover());
    Ok(())
}

#[test]
fn reload_and_secondary_windows_keep_dev_policy() -> Result<()> {
    for enabled in [false, true] {
        let mut s = Session::new(editor_package(), VIEW)?;
        if enabled {
            s.app.enable_tools();
            s.app.debug_key("F12")?;
        }
        s.app.set_dev_bindings(DevBindings::Disabled);
        s.app.reload(editor_package())?;
        assert_eq!(s.app.tools.enabled(), enabled);
        assert_eq!(s.app.tools.inspecting_hover(), enabled);
        assert_eq!(s.app.dev_bindings(), DevBindings::Disabled);
        let (child, ()) = s.app.secondary("child", |_| Ok(()))?;
        assert_eq!(child.tools.enabled(), enabled);
        assert_eq!(child.dev_bindings(), DevBindings::Disabled);
    }
    Ok(())
}

#[test]
fn gui_frame_records_damage_and_clipped_dev_panel() -> Result<()> {
    use crate::app::paint::list::PaintItem;
    use anyrender::ImageRenderer;
    use anyrender_vello_cpu::VelloCpuImageRenderer;

    let (mut s, _) = start(surface_package())?;
    let font = include_bytes!("../../../../../examples/priv/assets/glui-grid.ttf");
    s.register_fonts([peniko::Blob::new(Arc::new(font.to_vec()))]);
    let mut list = PaintList::default();
    s.app.enable_tools();
    s.app.debug_key("F7")?;
    s.app.update(Value::string("replacement"))?;
    s.prepare_frame()?.record_into(&mut list);
    assert!(matches!(list.items.last(), Some(PaintItem::Ring(_))));
    let damage_rings = list.rings.len();
    s.app.debug_key("F12")?;
    let frame = s.prepare_frame()?;
    frame.record_into(&mut list);
    assert!(matches!(list.items.last(), Some(PaintItem::PopClip)));
    assert!(list.items.windows(3).any(|items| matches!(
        items,
        [
            PaintItem::Ring(_),
            PaintItem::Rect(..),
            PaintItem::PushClip(_)
        ]
    )));
    assert!(
        list.items
            .iter()
            .any(|item| matches!(item, PaintItem::GlyphRun(_)))
    );
    let mut renderer = VelloCpuImageRenderer::new(frame.size.0, frame.size.1);
    let (mut direct, mut recorded) = (Vec::new(), Vec::new());
    renderer.render_to_vec(|scene| frame.paint_into(scene), &mut direct);
    renderer.reset();
    renderer.render_to_vec(|scene| list.lower_to(scene), &mut recorded);
    assert!(direct == recorded);

    s.app.debug_key("Escape")?;
    s.prepare_frame()?.record_into(&mut list);
    // The focused surface can have its own focus ring.
    assert_eq!(list.rings.len() + 1, damage_rings);
    Ok(())
}

#[test]
fn surface_receives_platform_key_metadata() -> Result<()> {
    let (mut s, probe) = start(surface_package())?;
    const MODS: Modifiers = Modifiers {
        control: true,
        shift: false,
        alt: false,
        meta: false,
    };
    let details = ModifierDetails {
        sides: ModifierSides {
            right_control: Some(true),
            ..Default::default()
        },
        caps_lock: Some(false),
        num_lock: Some(true),
    };
    s.handle(InputEvent::PlatformModifiers {
        modifiers: MODS,
        details,
    })?;
    probe.0.lock().unwrap().observe_key = Some(|k| {
        assert_eq!(k.logical_key, Key::Dead(Some('^')));
        assert_eq!(k.key_without_modifiers, Key::Character("ê"));
        assert_eq!(k.location, KeyLocation::Numpad);
        assert_eq!(k.text, Some("^"));
        assert_eq!(k.text_with_all_modifiers, Some("\u{1e}"));
        assert_eq!(k.modifiers, MODS);
        assert_eq!(k.modifier_details.sides.right_control, Some(true));
        assert_eq!(k.modifier_details.caps_lock, Some(false));
        assert_eq!(k.modifier_details.num_lock, Some(true));
    });
    s.handle(InputEvent::PlatformKey {
        code: "Numpad6",
        text: Some("^"),
        event: KeyEvent {
            physical_key: KeyCode(6),
            logical_key: Key::Dead(Some('^')),
            key_without_modifiers: Key::Character("ê"),
            location: KeyLocation::Numpad,
            text: None,
            text_with_all_modifiers: Some("\u{1e}"),
            repeat: false,
            state: ElementState::Pressed,
        },
    })?;
    assert_eq!(probe.0.lock().unwrap().keys, [("Dead".into(), true, false)]);
    Ok(())
}

#[test]
fn only_live_focused_surface_receives_modifier_transitions() -> Result<()> {
    let (mut s, probe) = start(surface_package())?;
    let modifiers = Modifiers {
        shift: true,
        ..Default::default()
    };
    let details = ModifierDetails {
        caps_lock: Some(true),
        ..Default::default()
    };
    s.handle(InputEvent::ModifiersChanged(modifiers))?;
    for _ in 0..2 {
        s.handle(InputEvent::PlatformModifiers { modifiers, details })?;
    }
    s.handle(InputEvent::Focused(false))?;
    assert_eq!(s.input.modifier_details, ModifierDetails::default());
    s.handle(InputEvent::ModifiersChanged(modifiers))?;
    s.handle(InputEvent::Focused(true))?;
    s.app.focused = None;
    s.handle(InputEvent::ModifiersChanged(Modifiers::default()))?;
    assert_eq!(
        probe.0.lock().unwrap().modifiers,
        [
            (modifiers, ModifierDetails::default()),
            (modifiers, details),
        ]
    );
    Ok(())
}

#[test]
fn playback_tracks_modifiers_without_notifying_the_surface() -> Result<()> {
    let (mut s, probe) = start(surface_package())?;
    let modifiers = Modifiers {
        shift: true,
        ..Default::default()
    };
    let details = ModifierDetails {
        caps_lock: Some(true),
        ..Default::default()
    };
    s.app.enable_tools();
    s.app.record("second".into(), Duration::ZERO);
    s.app.debug_key("F10")?;
    assert!(s.app.tools.paused());
    s.handle(InputEvent::PlatformModifiers { modifiers, details })?;
    assert!(probe.0.lock().unwrap().modifiers.is_empty());
    s.app.debug_key("Escape")?;
    s.input.restore_playback(&mut s.app, &s.host)?;
    assert_eq!(s.input.modifiers, modifiers);
    assert_eq!(s.input.modifier_details, details);
    assert!(probe.0.lock().unwrap().modifiers.is_empty());
    Ok(())
}

#[test]
fn composing_suppresses_surface_repeat_but_closes_the_press() -> Result<()> {
    let (mut s, probe) = start(surface_package())?;
    s.handle(key(ElementState::Pressed, false))?;
    s.handle(InputEvent::Composition(Ime::Enabled))?;
    s.handle(InputEvent::Composition(Ime::Preedit("文".into(), None)))?;
    assert_eq!(
        s.handle(key(ElementState::Pressed, true))?,
        EventOutcome::default()
    );
    assert!(s.handle(key(ElementState::Released, false))?.consumed);
    s.handle(InputEvent::Composition(Ime::Commit("文".into())))?;
    s.handle(key(ElementState::Pressed, true))?;
    s.handle(key(ElementState::Released, false))?;
    assert_eq!(
        probe.0.lock().unwrap().keys,
        [("c".into(), true, false), ("c".into(), false, false),]
    );
    Ok(())
}

#[test]
fn owner_gets_repeats_and_release_but_replacement_does_not() -> Result<()> {
    let (mut s, probe) = start(surface_package())?;
    s.handle(InputEvent::ModifiersChanged(Modifiers {
        control: true,
        ..Default::default()
    }))?;
    for event in [
        key(ElementState::Pressed, false),
        key(ElementState::Pressed, true),
        key(ElementState::Released, false),
        key(ElementState::Pressed, false),
    ] {
        assert!(s.handle(event)?.consumed);
    }
    s.app.update(Value::string("replacement"))?;
    s.prepare_frame()?;
    s.handle(press(Key::Named("Tab")))?;
    assert!(s.handle(key(ElementState::Pressed, true))?.consumed);
    assert!(s.handle(key(ElementState::Released, false))?.consumed);
    assert_eq!(
        probe.0.lock().unwrap().keys,
        [
            ("c".into(), true, false),
            ("c".into(), true, true),
            ("c".into(), false, false),
            ("c".into(), true, false)
        ]
    );
    Ok(())
}
#[test]
fn repeats_stop_when_focus_moves_to_a_sibling() -> Result<()> {
    let mut p = surface_package();
    let mut sibling = p.template.subs[0].sites[0].clone();
    sibling.parent = Some(0);
    p.template.subs[0].sites.push(sibling);
    let (mut s, probe) = start(p)?;
    s.handle(key(ElementState::Pressed, false))?;
    let sibling = &mut s.app.scene.nodes[2];
    sibling.attrs.extra_mut().tab_index = 0;
    let id = sibling.id;
    assert!(s.input.access_focus(&mut s.app, id, &s.host)?);
    assert_eq!(s.app.focused, Some(id));
    assert_eq!(
        s.handle(key(ElementState::Pressed, true))?,
        EventOutcome::new(false, true)
    );
    assert!(s.handle(key(ElementState::Released, false))?.consumed);
    assert_eq!(
        probe.0.lock().unwrap().keys,
        [("c".into(), true, false), ("c".into(), false, false)]
    );
    Ok(())
}

fn with_event_handler(mut p: Package, stop: bool) -> Package {
    p.program.functions.extend([
        Function {
            name: "capture".into(),
            arity: 1,
            registers: 3,
            locations: vec![],
            code: vec![
                Op::Bool(1, stop),
                Op::MakeVariant(2, 0, vec![0, 1]),
                Op::Return(2),
            ],
        },
        Function {
            name: "callback".into(),
            arity: 0,
            registers: 1,
            locations: vec![],
            code: vec![Op::Closure(0, 5, vec![]), Op::Return(0)],
        },
    ]);
    p
}

#[test]
fn capture_replacing_the_target_never_delivers_to_either_generation() -> Result<()> {
    for stop in [false, true] {
        let (mut s, probe) = start(with_event_handler(surface_package(), stop))?;
        s.app.scene.nodes[0]
            .attrs
            .handlers
            .push(crate::app::events::Handler {
                name: "key_down:Ctrl+Shift+t".into(),
                capture: true,
                callback: s.app.vm.call(6, &[])?,
            });
        s.input.press(&mut s.app, "Ctrl+Shift+t")?;
        assert_eq!(s.app.model.text()?, "Ctrl+Shift+t");
        assert!(probe.0.lock().unwrap().keys.is_empty());
    }
    Ok(())
}
fn mouse_button(position: Point, button: MouseButton, state: ElementState) -> InputEvent<'static> {
    InputEvent::PointerButton {
        position,
        button,
        state,
        kind: PointerKind::Mouse,
    }
}

#[test]
fn only_surface_presses_capture_until_the_last_release() -> Result<()> {
    use ElementState::{Pressed, Released};
    use MouseButton::{Left, Right};
    use PointerAction::{Down, Move, Up};

    let (mut s, probe) = start(surface_package())?;
    let transform = probe.0.lock().unwrap().geometry[0].local_to_window;
    let inside = transform * Point::new(8., 7.);
    let outside = transform * Point::new(170., 7.);
    let drag = || InputEvent::PointerMoved {
        position: outside,
        kind: PointerKind::Mouse,
    };
    s.handle(mouse_button(outside, Left, Pressed))?;
    s.handle(mouse_button(inside, Left, Released))?;
    s.handle(mouse_button(inside, Left, Pressed))?;
    s.handle(mouse_button(inside, Right, Pressed))?;
    s.handle(drag())?;
    s.handle(mouse_button(outside, Left, Released))?;
    s.handle(drag())?;
    s.handle(mouse_button(outside, Right, Released))?;
    assert!(!s.handle(drag())?.consumed);
    let log = probe.0.lock().unwrap();
    let events: Vec<_> = log
        .pointers
        .iter()
        .filter(|p| matches!(p.action, Down | Move | Up))
        .map(|p| (p.action, p.buttons))
        .collect();
    assert_eq!(
        events,
        [(Down, 1), (Down, 3), (Move, 3), (Up, 2), (Move, 2), (Up, 0)]
    );
    Ok(())
}

#[test]
fn middle_and_extra_buttons_have_distinct_masks() -> Result<()> {
    use MouseButton::{Middle, Other};

    let (mut s, probe) = start(surface_package())?;
    let position = probe.0.lock().unwrap().geometry[0].local_to_window * Point::new(8., 7.);
    for button in [Middle, Other(3), Other(4), Other(0), Other(1), Other(2)] {
        s.handle(mouse_button(position, button, ElementState::Pressed))?;
        s.handle(mouse_button(position, button, ElementState::Released))?;
    }
    let log = probe.0.lock().unwrap();
    let masks: Vec<_> = log
        .pointers
        .iter()
        .filter(|p| p.action == PointerAction::Down)
        .map(|p| p.buttons)
        .collect();
    assert_eq!(&masks[..3], &[4, 8, 16]);
    let mut used = 31;
    for &mask in &masks[3..] {
        assert!(mask.is_power_of_two() && mask & used == 0);
        used |= mask;
    }
    assert_eq!(used.count_ones(), 8);
    Ok(())
}

#[test]
fn prepared_caret_reaches_the_host_once_on_the_same_frame() -> Result<()> {
    let (mut s, probe) = start(surface_package())?;
    s.drain_actions();
    let caret = Rect::new(17., 5., 18., 16.);
    let transform = {
        let mut state = probe.0.lock().unwrap();
        state.next_caret = Some(caret);
        state.ports[0].invalidate();
        state.geometry[0].local_to_window
    };
    s.advance_frame(Instant::now())?;
    let actions = s.drain_actions();
    let [HostAction::SyncTextInput(update)] = actions.as_slice() else {
        panic!("expected one caret update");
    };
    assert_eq!(update.area, Some(transform.transform_rect_bbox(caret)));
    assert!(update.enable.is_none() && update.surrounding.is_none());
    s.prepare_frame()?;
    assert!(s.drain_actions().is_empty());
    Ok(())
}

#[test]
fn surface_cursor_tracks_local_pixels_and_stationary_invalidations() -> Result<()> {
    let (mut s, probe) = start(surface_package())?;
    s.drain_actions();
    s.app.scene.nodes[1].attrs.extra_mut().cursor = Some(Cursor::Text);
    let transform = probe.0.lock().unwrap().geometry[0].local_to_window;
    let moved = |x| InputEvent::PointerMoved {
        position: transform * Point::new(x, 7.),
        kind: PointerKind::Mouse,
    };
    s.handle(moved(8.))?;
    assert!(matches!(
        s.drain_actions().as_slice(),
        [HostAction::SetCursor(Cursor::Text)]
    ));
    {
        let mut state = probe.0.lock().unwrap();
        state.next_cursor = Some(Cursor::Pointer);
        state.ports[0].invalidate();
    }
    s.prepare_frame()?;
    assert!(matches!(
        s.drain_actions().as_slice(),
        [HostAction::SetCursor(Cursor::Pointer)]
    ));
    s.prepare_frame()?;
    assert!(s.drain_actions().is_empty());
    s.handle(moved(24.))?;
    assert!(matches!(
        s.drain_actions().as_slice(),
        [HostAction::SetCursor(Cursor::Text)]
    ));
    s.handle(mouse_button(
        transform * Point::new(24., 7.),
        MouseButton::Left,
        ElementState::Pressed,
    ))?;
    s.handle(moved(-5.))?;
    assert!(matches!(
        s.drain_actions().as_slice(),
        [HostAction::SetCursor(Cursor::Pointer)]
    ));
    Ok(())
}

#[test]
fn captured_pointer_uses_content_pixels_until_cancel() -> Result<()> {
    for reason in ["blur", "unmount", "modal", "occluded", "blocked", "hidden"] {
        let mut package = with_event_handler(surface_package(), false);
        let mut sibling = package.template.subs[0].sites[0].clone();
        sibling.parent = Some(0);
        package.template.subs[0].sites.push(sibling);
        let (mut s, probe) = start(package)?;
        let g = probe.0.lock().unwrap().geometry[0];
        let position = g.local_to_window * Point::new(8., 7.);
        s.handle(InputEvent::PointerEntered { position })?;
        s.handle(InputEvent::Wheel {
            delta: WheelDelta::LineDelta(1., -2.),
            phase: WheelPhase::Moved,
        })?;
        s.handle(InputEvent::PointerButton {
            position,
            kind: PointerKind::Mouse,
            button: MouseButton::Right,
            state: ElementState::Pressed,
        })?;
        let outside = g.local_to_window * Point::new(170., 7.);
        s.handle(InputEvent::PointerMoved {
            position: outside,
            kind: PointerKind::Mouse,
        })?;
        match reason {
            "blur" => {
                s.handle(InputEvent::Focused(false))?;
            }
            "modal" => {
                let attrs = &mut s.app.scene.nodes[2].attrs;
                attrs.id = "dialog".into();
                attrs.extra_mut().layer = Some(crate::app::events::LayerKind::Modal);
                attrs.handlers.push(crate::app::events::Handler {
                    name: "layer_escape".into(),
                    capture: false,
                    callback: s.app.vm.call(6, &[])?,
                });
                s.app.scene.reindex();
                s.input.settle(&mut s.app, &s.host)?;
                s.handle(press(Key::Named("Escape")))?;
                assert_eq!(s.app.model.text()?, "");
            }
            "occluded" => s.set_occluded(true),
            "blocked" => {
                s.app.scene.nodes[1].attrs.extra_mut().inert = true;
                s.app.scene.reindex();
                s.input.settle(&mut s.app, &s.host)?;
            }
            "hidden" => {
                s.set_viewport(Viewport {
                    size: (1, 1),
                    ..VIEW
                })?;
                s.prepare_frame()?;
            }
            _ => s.app.update(Value::string("gone"))?,
        }
        let log = probe.0.lock().unwrap();
        assert_eq!(log.wheels[0].unit, WheelUnit::Line);
        assert_eq!(log.wheels[0].delta, Point::new(1., -2.));
        let down = log
            .pointers
            .iter()
            .find(|p| p.action == PointerAction::Down)
            .unwrap();
        assert!(down.button == Some(MouseButton::Right) && down.buttons == 2);
        assert_eq!(down.position, Point::new(8., 7.));
        assert!(
            log.pointers
                .iter()
                .any(|p| p.action == PointerAction::Move && p.position == Point::new(170., 7.))
        );
        assert_eq!(
            log.pointers.last().unwrap().action,
            PointerAction::Cancel,
            "{reason}"
        );
        if reason == "hidden" {
            // Layout can reveal the focused surface again, but cannot restore its grab.
            assert!(log.focus.starts_with(&[true, false]));
        } else {
            assert_eq!(log.focus, [true, false], "{reason}");
        }
        drop(log);
        assert!(
            !s.handle(InputEvent::PointerMoved {
                position,
                kind: PointerKind::Mouse,
            })?
            .consumed,
            "{reason}"
        );
        if reason == "unmount" {
            let moved = *probe.0.lock().unwrap().pointers.last().unwrap();
            assert_eq!(moved.action, PointerAction::Move);
            assert_eq!(moved.buttons, 0);
        }
    }
    Ok(())
}
#[test]
fn text_sync_is_generation_scoped_and_private() -> Result<()> {
    let (mut s, probe) = start(surface_package())?;
    let g = probe.0.lock().unwrap().geometry[0];
    let first = s
        .drain_actions()
        .into_iter()
        .find_map(|a| {
            if let HostAction::SyncTextInput(t) = a {
                Some(t)
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(
        first.area,
        Some(
            g.local_to_window
                .transform_rect_bbox(Rect::new(3., 4., 4., 15.))
        )
    );
    let context = first.surrounding.unwrap();
    assert_eq!(
        (context.text.as_str(), context.anchor, context.caret),
        ("a文b", 1, 4)
    );
    for edit in [Ime::Enabled, Ime::Preedit("文".into(), Some((1, 2)))] {
        s.handle(InputEvent::Composition(edit))?;
    }
    s.handle(key(ElementState::Pressed, false))?;
    s.handle(InputEvent::Composition(Ime::Commit("文".into())))?;
    s.handle(key(ElementState::Released, false))?;
    assert!(probe.0.lock().unwrap().keys.is_empty());
    assert_eq!(probe.0.lock().unwrap().commits, ["文"]);
    s.app.update(Value::string("next"))?;
    s.prepare_frame()?;
    let id = s.app.scene.nodes[1].id;
    s.input.access_focus(&mut s.app, id, &s.host)?;
    assert!(s.drain_actions().iter().any(|a|matches!(a,HostAction::SyncTextInput(t) if t.client!=first.client && t.surrounding.is_some())));
    s.handle(InputEvent::Composition(Ime::Enabled))?;
    s.handle(InputEvent::Composition(Ime::Preedit("draft".into(), None)))?;
    s.app.scene.nodes[0].attrs.extra_mut().a11y_private = true;
    s.input.settle(&mut s.app, &s.host)?;
    assert!(s.drain_actions().iter().any(|a|matches!(a,HostAction::SyncTextInput(t) if t.enable==Some(Mode::Password) && t.surrounding.is_none())));
    assert_eq!(probe.0.lock().unwrap().cancellations, 1);
    s.input.access_blur(&mut s.app, id, &s.host)?;
    assert_eq!(probe.0.lock().unwrap().cancellations, 1);
    Ok(())
}

#[test]
fn editor_mode_change_clears_preedit_without_blurring() -> Result<()> {
    let mut s = Session::new(editor(false), VIEW)?;
    s.handle(press(Key::Named("Tab")))?;
    s.handle(InputEvent::Composition(Ime::Enabled))?;
    s.handle(InputEvent::Composition(Ime::Preedit("draft".into(), None)))?;
    assert!(s.app.painter.is_composing());
    s.app.scene.nodes[1].attrs.extra_mut().mode = "password".into();
    s.input.settle(&mut s.app, &s.host)?;
    assert!(!s.app.painter.is_composing());
    assert_eq!(s.app.focused, Some(s.app.scene.nodes[1].id));
    Ok(())
}
