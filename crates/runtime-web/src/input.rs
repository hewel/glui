use crate::WebHost;
use anyhow::Result;
use glui_runtime_core::{
    Cursor, ElementState, EventOutcome, InputEvent, Modifiers, MouseButton, PointerId, PointerKind,
    Viewport, WheelDelta, WheelPhase,
};
use peniko::kurbo::Point;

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
    modifiers: Modifiers,
    mode: u32,
    x: f64,
    y: f64,
) -> Result<EventOutcome> {
    if modifiers.control {
        return Ok(EventOutcome::default());
    }
    host.handle(InputEvent::ModifiersChanged(modifiers))?;
    // Wheel has no position in core. Refresh the hit without dispatching a drag move.
    host.handle(InputEvent::PointerEntered { position })?;
    host.handle(InputEvent::Wheel {
        delta: wheel_delta(host.viewport(), mode, x, y, modifiers.shift),
        phase: WheelPhase::Moved,
    })
}

fn button(value: i16) -> MouseButton {
    match value {
        0 => MouseButton::Left,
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
        modifiers: Modifiers,
    ) -> Result<EventOutcome> {
        if self.capture.is_some_and(|p| p.id != pointer.id) {
            return Ok(EventOutcome::default());
        }
        // Normal release is followed by lostpointercapture. Don't cancel a click
        // or clear mouse hover when the grab has already been retired.
        if matches!(name, "lostpointercapture" | "pointerup") && self.capture.is_none() {
            return Ok(EventOutcome::default());
        }
        host.handle(InputEvent::ModifiersChanged(modifiers))?;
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
) -> (Option<Point>, Modifiers) {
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
    (point, modifiers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::viewport;
    use glui_bytecode::{AttrSource, Content, Kind, Modifier, Site, Style};
    use glui_runtime_core::{Instant, app::input::editor_package};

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
                        Modifiers::default(),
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
        assert!(!wheel(&mut host, at, ctrl, 0, 0., 50.)?.prevent_default);
        assert!(!wheel(&mut host, at, Modifiers::default(), 0, 0., -1.)?.prevent_default);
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
        assert!(button(2) == MouseButton::Right && button(1) == MouseButton::Other(1));
        let at = Some(Point::new(20., 20.));
        for (name, cursor) in [
            ("pointerenter", Some("grab")),
            ("pointermove", None),
            ("pointerdown", Some("grabbing")),
            ("pointerup", Some("grab")),
            ("lostpointercapture", None),
            ("pointerleave", Some("default")),
        ] {
            input.pointer(&mut host, name, mouse, at, Modifiers::default())?;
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
                            Modifiers::default(),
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
                            Modifiers::default(),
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
