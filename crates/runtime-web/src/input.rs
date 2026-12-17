use crate::WebHost;
use anyhow::Result;
use glui_runtime_core::{
    Cursor, EditCommand, ElementState, EventOutcome, InputEvent, Key, KeyCode, KeyEvent,
    KeyLocation, ModifierDetails, Modifiers, MouseButton, PointerId, PointerKind, Viewport,
    WheelDelta, WheelPhase,
};
use peniko::kurbo::Point;

macro_rules! named {
    ($($key:ident)*) => {
        fn logical(key: &str) -> Key<'_> {
            if key == "Dead" {
                Key::Dead(None)
            } else if matches!(key, $(stringify!($key))|*) {
                Key::Named(key)
            } else {
                Key::Character(key)
            }
        }
    };
}
glui_runtime_core::named_keys!(named);

pub(crate) fn location(value: u32) -> KeyLocation {
    match value {
        0 => KeyLocation::Standard,
        1 => KeyLocation::Left,
        2 => KeyLocation::Right,
        3 => KeyLocation::Numpad,
        _ => KeyLocation::Unknown,
    }
}

pub(crate) fn locks(state: impl Fn(&str) -> bool) -> ModifierDetails {
    ModifierDetails {
        caps_lock: Some(state("CapsLock")),
        num_lock: Some(state("NumLock")),
        ..Default::default()
    }
}

pub(crate) struct Keyboard<'a> {
    pub key: &'a str,
    pub code: &'a str,
    pub location: KeyLocation,
    pub details: ModifierDetails,
    pub repeat: bool,
    pub state: ElementState,
    pub modifiers: Modifiers,
    pub alt_graph: bool,
}

impl Keyboard<'_> {
    pub fn send(mut self, host: &mut WebHost) -> Result<bool> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        if self.alt_graph {
            self.modifiers.control = false;
            self.modifiers.alt = false;
        }
        let m = self.modifiers;
        let key = logical(self.key);
        let shortcut = (m.control || m.meta) && !m.alt;
        let plain = match key {
            Key::Character(s) if shortcut && !s.is_ascii() && self.code.starts_with("Key") => {
                Key::Character(&self.code[3..])
            }
            Key::Character(_) if self.code.starts_with("Digit") => Key::Character(&self.code[5..]),
            _ => key,
        };
        let mut hash = DefaultHasher::new();
        if self.code.is_empty() {
            self.key
        } else {
            self.code
        }
        .hash(&mut hash);
        host.handle(InputEvent::PlatformModifiers {
            modifiers: m,
            details: self.details,
        })?;
        // DOM key is the layout-resolved value, not necessarily inserted text.
        let text = match key {
            Key::Character(value) if self.state == ElementState::Pressed => Some(value),
            _ => None,
        };
        let outcome = host.handle(InputEvent::PlatformKey {
            code: self.code,
            text: text.filter(|value| !shortcut && value.chars().count() == 1),
            event: KeyEvent {
                physical_key: KeyCode(hash.finish()),
                logical_key: key,
                key_without_modifiers: plain,
                location: self.location,
                text_with_all_modifiers: text,
                // Only DOM input owns printable text. Core still sees key bindings.
                text: None,
                state: self.state,
                repeat: self.repeat,
            },
        })?;
        // Core subscriptions (unlike node handlers) don't mark an event consumed.
        Ok(outcome.prevent_default || (shortcut && matches!(plain, Key::Character("k" | "K"))))
    }
}

pub(crate) fn copy(
    host: &mut WebHost,
    cut: bool,
    write: impl FnOnce(&str) -> bool,
) -> Result<bool> {
    if !host.selected_text().as_deref().is_some_and(write) {
        return Ok(false);
    }
    if cut {
        host.handle(EditCommand::Cut.into())?;
    }
    Ok(true)
}

pub(crate) fn paste(host: &mut WebHost, text: String) -> Result<()> {
    host.handle(EditCommand::Paste(text).into())?;
    Ok(())
}

pub(crate) fn position(
    view: Viewport,
    (left, top, width, height): (f64, f64, f64, f64),
    (x, y): (f64, f64),
) -> Option<Point> {
    let (w, h) = view.size;
    if width <= 0. || height <= 0. || w == 0 || h == 0 {
        return None;
    }
    // Don't clamp: a captured drag can travel beyond any canvas edge.
    Some(Point::new(
        (x - left) * f64::from(w) / width,
        (y - top) * f64::from(h) / height,
    ))
}

fn wheel_delta(view: Viewport, mode: u32, x: f64, y: f64, shift: bool) -> WheelDelta {
    let (x, y) = if shift && x == 0. { (y, 0.) } else { (x, y) };
    // Core negates winit deltas to get scroll offsets. DOM already gives offsets.
    match mode {
        1 => WheelDelta::LineDelta(-x as f32, -y as f32),
        2 => WheelDelta::PixelDelta(Point::new(
            -x * f64::from(view.size.0),
            -y * f64::from(view.size.1),
        )),
        _ => WheelDelta::PixelDelta(Point::new(-x * view.scale, -y * view.scale)),
    }
}

pub(crate) fn wheel(
    host: &mut WebHost,
    position: Point,
    (modifiers, details): (Modifiers, ModifierDetails),
    mode: u32,
    x: f64,
    y: f64,
) -> Result<EventOutcome> {
    host.handle(InputEvent::PlatformModifiers { modifiers, details })?;
    use glui_runtime_core::{SurfaceWheel, WheelUnit};
    let view = host.viewport();
    let (unit, scale) = match mode {
        1 => (WheelUnit::Line, 1.),
        2 => (WheelUnit::Page, 1.),
        _ => (WheelUnit::Pixel, view.scale),
    };
    host.handle(InputEvent::PlatformWheel {
        delta: wheel_delta(view, mode, x, y, modifiers.shift),
        raw: SurfaceWheel {
            position,
            delta: Point::new(-x * scale, -y * scale),
            unit,
            phase: WheelPhase::Moved,
            modifiers,
        },
    })
}

fn button(value: i16) -> MouseButton {
    match value {
        0 => MouseButton::Left,
        1 => MouseButton::Middle,
        2 => MouseButton::Right,
        n => MouseButton::Other(n as u8),
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Pointer {
    pub id: i32,
    pub kind: PointerKind,
    pub button: MouseButton,
}

impl Pointer {
    pub fn new(id: i32, touch: bool, value: i16) -> Self {
        Self {
            id,
            kind: if touch {
                PointerKind::Touch(PointerId(id as usize))
            } else {
                PointerKind::Mouse
            },
            button: button(value),
        }
    }
}

#[derive(Default)]
pub(crate) struct Input {
    pub capture: Option<Pointer>,
    cursor: Option<Cursor>,
}

impl Input {
    pub fn cursor_change(&mut self, cursor: Cursor) -> Option<&'static str> {
        (self.cursor.replace(cursor) != Some(cursor)).then(|| cursor.name())
    }

    pub fn focus(&mut self, host: &mut WebHost, active: bool) -> Result<()> {
        if !active {
            // A canvas without tabindex may receive a grab while already inactive.
            if self.capture.take().is_some() {
                host.cancel_pointer()?;
            }
        }
        host.handle(InputEvent::Focused(active))?;
        Ok(())
    }

    pub fn pointer(
        &mut self,
        host: &mut WebHost,
        name: &str,
        pointer: Pointer,
        position: Option<Point>,
        (modifiers, details): (Modifiers, ModifierDetails),
    ) -> Result<EventOutcome> {
        if self.capture.is_some_and(|p| p.id != pointer.id) {
            return Ok(EventOutcome::default());
        }
        // Normal release is followed by lostpointercapture. Don't cancel a click
        // or clear mouse hover when the grab has already been retired.
        if matches!(name, "lostpointercapture" | "pointerup") && self.capture.is_none() {
            return Ok(EventOutcome::default());
        }
        host.handle(InputEvent::PlatformModifiers { modifiers, details })?;
        let kind = pointer.kind;
        if matches!(name, "pointercancel" | "lostpointercapture")
            || (name == "pointerup" && position.is_none())
        {
            if self.capture.take().is_some() {
                host.cancel_pointer()?;
            }
            return host.handle(InputEvent::PointerLeft { position, kind });
        }
        if name == "pointerleave" {
            return host.handle(InputEvent::PointerLeft { position, kind });
        }
        let Some(position) = position else {
            return Ok(EventOutcome::default());
        };
        host.handle(match name {
            "pointerenter" => InputEvent::PointerEntered { position },
            "pointermove" => InputEvent::PointerMoved { position, kind },
            "pointerdown" => {
                self.capture = Some(pointer);
                InputEvent::PointerButton {
                    position,
                    kind,
                    button: pointer.button,
                    state: ElementState::Pressed,
                }
            }
            "pointerup" => {
                let pressed = self.capture.take().unwrap();
                InputEvent::PointerButton {
                    position,
                    kind: pressed.kind,
                    button: pressed.button,
                    state: ElementState::Released,
                }
            }
            _ => unreachable!(),
        })
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn sample(
    host: &WebHost,
    canvas: &web_sys::HtmlCanvasElement,
    event: &web_sys::MouseEvent,
) -> (Option<Point>, (Modifiers, ModifierDetails)) {
    let rect = canvas.get_bounding_client_rect();
    let point = position(
        host.viewport(),
        (rect.left(), rect.top(), rect.width(), rect.height()),
        (f64::from(event.client_x()), f64::from(event.client_y())),
    );
    let modifiers = Modifiers {
        control: event.ctrl_key(),
        shift: event.shift_key(),
        alt: event.alt_key(),
        meta: event.meta_key(),
    };
    (
        point,
        (modifiers, locks(|name| event.get_modifier_state(name))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::viewport;
    use glui_bytecode::{AttrSource, Content, Kind, Modifier, Site, Style};
    use glui_runtime_core::{Instant, app::input::editor_package};

    fn editor(password: bool, mac: bool) -> Result<WebHost> {
        use glui_bytecode::{Function, Op, Slot, SlotKind};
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
        package.template.subs[0].sites.push(Site {
            parent: Some(0),
            content: Content::Element {
                kind: Kind::Input,
                style: 0,
                text: String::new(),
                placeholder: String::new(),
                binding: Some(0),
                click: Some(1),
                input: Some(2),
            },
            modifiers: vec![Modifier::Attr(AttrSource::Static {
                key: "mode".into(),
                value: if password { "password" } else { "text" }.into(),
            })],
        });
        WebHost::stage(&package.encode()?, 400., 200., 1., mac)
    }

    fn key<'a>(key: &'a str, code: &'a str) -> Keyboard<'a> {
        Keyboard {
            key,
            code,
            location: location(0),
            details: locks(|_| false),
            state: ElementState::Pressed,
            repeat: false,
            modifiers: Modifiers::default(),
            alt_graph: false,
        }
    }

    fn primary<'a>(name: &'a str, code: &'a str, mac: bool) -> Keyboard<'a> {
        let mut k = key(name, code);
        k.modifiers.control = !mac;
        k.modifiers.meta = mac;
        k
    }

    #[test]
    fn grid_can_own_clipboard_chords_and_page_wheel() -> Result<()> {
        use glui_runtime_core::{
            WheelUnit,
            app::input::surface_fixture::{Probe, surface_package},
        };
        let probe = Probe::default();
        probe.0.lock().unwrap().interactive = true;
        let mut host = WebHost::configured(
            &surface_package().encode()?,
            viewport(100., 100., 2.)?,
            false,
            Default::default(),
            probe.catalog(),
        )?;
        host.paint(Instant::now())?;
        key("Tab", "Tab").send(&mut host)?;
        probe.0.lock().unwrap().observe_key = Some(|k| {
            assert_eq!(k.text, None);
            assert_eq!(
                k.logical_key,
                Key::Character(k.text_with_all_modifiers.unwrap())
            );
            assert_eq!(k.modifier_details.caps_lock, Some(false));
            assert_eq!(k.modifier_details.num_lock, Some(true));
        });
        for c in ["c", "x", "v"] {
            let code = format!("Key{c}");
            let mut event = primary(c, &code, false);
            event.details = locks(|name| name == "NumLock");
            assert!(event.send(&mut host)?);
        }
        let geometry = *probe.0.lock().unwrap().geometry.last().unwrap();
        let at = geometry.local_to_window * Point::new(12., 12.);
        assert!(wheel(&mut host, at, Default::default(), 2, 0., 1.)?.prevent_default);
        let s = probe.0.lock().unwrap();
        assert_eq!(s.keys.len(), 3);
        assert_eq!(s.wheels[0].unit, WheelUnit::Page);
        assert_eq!(s.wheels[0].position, Point::new(12., 12.));
        assert_eq!(s.wheels[0].delta.y, -1.);
        Ok(())
    }

    #[test]
    fn dom_dead_keys_and_locations() {
        assert_eq!(logical("Dead"), Key::Dead(None));
        assert_eq!(
            [0, 1, 2, 3, 4].map(location),
            [
                KeyLocation::Standard,
                KeyLocation::Left,
                KeyLocation::Right,
                KeyLocation::Numpad,
                KeyLocation::Unknown,
            ]
        );
    }

    #[test]
    fn keyboard_and_printable_dom_input() -> Result<()> {
        use glui_runtime_core::{CompositionEvent, HostAction};
        for mac in [false, true] {
            let mut host = editor(false, mac)?;
            assert!(key("Tab", "Tab").send(&mut host)?);
            assert!(matches!(
                host.text_input.take(),
                Some(HostAction::SyncTextInput(_))
            ));
            host.handle(InputEvent::Composition(CompositionEvent::Enabled))?;
            assert!(primary("k", "KeyK", mac).send(&mut host)?);
            assert!(matches!(logical("Escape"), Key::Named("Escape")));
            assert!(key("ArrowDown", "ArrowDown").send(&mut host)?);
            primary("a", "KeyA", !mac).send(&mut host)?;
            assert_eq!(host.selected_text().as_deref(), None);
            primary("a", "KeyA", mac).send(&mut host)?;
            assert_eq!(host.selected_text().as_deref(), Some("unsaved"));
            let mut alt = primary("a", "KeyA", false);
            alt.modifiers.alt = true;
            alt.alt_graph = true;
            assert!(!alt.send(&mut host)?);
            assert_eq!(host.selected_text().as_deref(), Some("unsaved"));
            assert!(!key("a", "KeyA").send(&mut host)?);
            assert_eq!(host.selected_text().as_deref(), Some("unsaved"));
            let event = crate::ime::Phase::Idle
                .input("insertText", false, "a".into())
                .unwrap();
            host.handle(InputEvent::Composition(event))?;
            primary("a", "KeyA", mac).send(&mut host)?;
            assert_eq!(host.selected_text().as_deref(), Some("a"));
            assert!(key("Backspace", "Backspace").send(&mut host)?);
            primary("a", "KeyA", mac).send(&mut host)?;
            assert_eq!(host.selected_text().as_deref(), None);
        }
        Ok(())
    }

    #[test]
    fn clipboard_requires_successful_write_and_never_exports_passwords() -> Result<()> {
        use glui_runtime_core::HostAction;
        for password in [false, true] {
            let mut host = editor(password, false)?;
            key("Tab", "Tab").send(&mut host)?;
            primary("a", "KeyA", false).send(&mut host)?;
            let Some(HostAction::SyncTextInput(state)) = host.text_input.take() else {
                panic!()
            };
            assert_eq!(
                state.surrounding.map(|s| s.text).as_deref(),
                (!password).then_some("unsaved")
            );
            for (name, code) in [("c", "KeyC"), ("x", "KeyX"), ("v", "KeyV")] {
                assert!(!primary(name, code, false).send(&mut host)?);
            }
            let expected = (!password).then_some("unsaved");
            assert!(!copy(&mut host, true, |_| false)?);
            assert_eq!(host.selected_text().as_deref(), expected);
            for cut in [false, true] {
                let mut written = None;
                assert_eq!(
                    copy(&mut host, cut, |s| {
                        written = Some(s.to_owned());
                        true
                    })?,
                    !password
                );
                assert_eq!(written.as_deref(), expected);
                assert_eq!(
                    host.selected_text().as_deref(),
                    if cut { None } else { expected }
                );
            }
            paste(&mut host, "中文😀".into())?;
            primary("a", "KeyA", false).send(&mut host)?;
            assert_eq!(
                host.selected_text().as_deref(),
                (!password).then_some("中文😀")
            );
            if password {
                assert!(
                    !matches!(host.text_input, Some(HostAction::SyncTextInput(s)) if s.surrounding.is_some())
                );
            }
        }
        Ok(())
    }

    fn pane(scale: f64) -> Result<WebHost> {
        let mut package = editor_package();
        let template = &mut package.template;
        let root = &mut template.styles[0];
        root.property(Default::default(), "overflow", [2, 0, 0, 0])
            .unwrap();
        root.property(Default::default(), "start", [0; 4]).unwrap();
        let mut child = Style::default();
        for (key, size) in [("width", 100), ("height", 200)] {
            child
                .property(Default::default(), key, [size, 0, 0, 0])
                .unwrap();
        }
        template.styles.push(child);
        let attr = |key: &str, value: &str| {
            Modifier::Attr(AttrSource::Static {
                key: key.into(),
                value: value.into(),
            })
        };
        template.subs[0].sites.push(Site {
            parent: Some(0),
            content: Content::Element {
                kind: Kind::Column,
                style: 1,
                text: String::new(),
                placeholder: String::new(),
                binding: None,
                click: None,
                input: None,
            },
            modifiers: vec![attr("drag_source", "true"), attr("cursor", "grab")],
        });
        WebHost::new(&package.encode()?, 100., 100., scale)
    }

    #[test]
    fn wheel_units_and_boundaries_on_scrollable_session() -> Result<()> {
        for scale in [1., 2.] {
            for (mode, amount, pixels) in [(0, 12.5, 12.5), (1, 1.5, 60.), (2, 0.75, 75.)] {
                let mut host = pane(scale)?;
                let mut scroll = |mode, y| -> Result<bool> {
                    Ok(wheel(
                        &mut host,
                        Point::new(20., 20.),
                        Default::default(),
                        mode,
                        0.,
                        y,
                    )?
                    .prevent_default)
                };
                // Probe the exact remaining distance to each edge. The viewport
                // is 100 logical pixels tall and the content is 200.
                assert!(!scroll(mode, -amount)?);
                assert!(scroll(mode, amount)?);
                assert!(scroll(0, 100. - pixels - 0.25)?);
                assert!(scroll(0, 0.25)?);
                assert!(!scroll(0, 0.25)?);
                assert!(scroll(mode, -amount)?);
                assert!(scroll(0, pixels - 100. + 0.25)?);
                assert!(scroll(0, -0.25)?);
                assert!(!scroll(0, -0.25)?);
            }
        }
        Ok(())
    }

    #[test]
    fn zoom_bubbles_and_shift_uses_horizontal_axis_once() -> Result<()> {
        let mut host = pane(2.)?;
        let ctrl = Modifiers {
            control: true,
            ..Default::default()
        };
        let at = Point::new(15., 20.);
        assert!(!wheel(&mut host, at, (ctrl, Default::default()), 0, 0., 50.)?.prevent_default);
        assert!(!wheel(&mut host, at, Default::default(), 0, 0., -1.)?.prevent_default);
        let view = viewport(130., 70., 2.)?;
        for (x, y) in [(0., 1.), (1., 0.)] {
            let WheelDelta::PixelDelta(delta) = wheel_delta(view, 2, x, y, true) else {
                panic!()
            };
            assert_eq!(delta, Point::new(-260., 0.));
        }
        Ok(())
    }

    #[test]
    fn css_transform_and_budget_use_actual_backing_dimensions() -> Result<()> {
        let view = viewport(2000., 2000., 3.)?;
        let rect = (10.5, 25., 1000., 500.);
        assert_eq!(
            position(view, rect, (260.5, 275.)),
            Some(Point::new(500., 1000.))
        );
        assert_eq!(
            position(view, rect, (1011., 0.)),
            Some(Point::new(2001., -100.))
        );
        assert!(position(view, (0., 0., 0., 50.), (1., 2.)).is_none());
        assert!(position(viewport(0., 100., 1.)?, rect, (1., 2.)).is_none());
        Ok(())
    }

    #[test]
    fn cursor_is_coalesced_and_normal_capture_loss_preserves_hover() -> Result<()> {
        let mut host = pane(1.)?;
        let mut input = Input::default();
        let mouse = Pointer::new(1, false, 0);
        assert!(mouse.button == MouseButton::Left);
        assert!(button(1) == MouseButton::Middle);
        assert!(button(2) == MouseButton::Right);
        assert!(button(3) == MouseButton::Other(3));
        assert!(button(4) == MouseButton::Other(4));
        let at = Some(Point::new(20., 20.));
        for (name, cursor) in [
            ("pointerenter", Some("grab")),
            ("pointermove", None),
            ("pointerdown", Some("grabbing")),
            ("pointerup", Some("grab")),
            ("lostpointercapture", None),
            ("pointerleave", Some("default")),
        ] {
            input.pointer(&mut host, name, mouse, at, Default::default())?;
            assert_eq!(input.cursor_change(host.cursor()), cursor, "{name}");
        }
        assert!(input.capture.is_none());
        Ok(())
    }

    #[test]
    fn interrupted_scrollbar_and_edge_drags_stop_without_release() -> Result<()> {
        for end in ["blur", "pointercancel", "lostpointercapture"] {
            for touch in [false, true] {
                let pointer = Pointer::new(7, touch, 0);
                assert!(pointer.kind.finger() == touch.then_some(PointerId(7)));
                for scrollbar in [false, true] {
                    let mut input = Input::default();
                    let mut host = pane(1.)?;
                    let x = if scrollbar { 95. } else { 20. };
                    let send = |input: &mut Input, host: &mut WebHost, name, y| {
                        input.pointer(
                            host,
                            name,
                            pointer,
                            Some(Point::new(x, y)),
                            Default::default(),
                        )
                    };
                    assert!(send(&mut input, &mut host, "pointerdown", 10.)?.consumed);
                    assert!(input.capture.is_some());
                    assert!(
                        send(
                            &mut input,
                            &mut host,
                            "pointermove",
                            if scrollbar { 30. } else { 95. }
                        )?
                        .consumed
                    );
                    if !scrollbar {
                        let deadline = host.wake_plan(Instant::now()).deadline.unwrap();
                        host.pump(deadline)?;
                        assert!(host.wake_plan(deadline).deadline.is_some());
                    }
                    if end == "blur" {
                        input.focus(&mut host, false)?;
                        input.focus(&mut host, true)?;
                    } else {
                        send(&mut input, &mut host, end, 0.)?;
                    }
                    assert!(input.capture.is_none());
                    assert!(host.wake_plan(Instant::now()).deadline.is_none());
                    assert!(!send(&mut input, &mut host, "pointermove", 50.)?.consumed);
                    assert!(
                        wheel(
                            &mut host,
                            Point::new(20., 20.),
                            Default::default(),
                            0,
                            0.,
                            -1.
                        )?
                        .prevent_default
                    );
                }
            }
        }
        Ok(())
    }
}
