use super::{App, input};
use anyhow::Result;
use input::{
    CompositionEvent, ElementState, EventOutcome, Host, HostAction, Input, InputEvent, Key,
    KeyCode, KeyEvent, KeyLocation, Mode, ModifierDetails, ModifierSides, Modifiers, MouseButton,
    PointerId, PointerKind, Viewport, WheelDelta, WheelPhase,
};
use kurbo::Point;
use winit::{
    cursor::CursorIcon,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{self, ButtonSource, Ime, PointerSource, TouchPhase, WindowEvent},
    keyboard::{self, NativeKeyCode, PhysicalKey},
    window::{
        ImeCapabilities, ImeEnableRequest, ImeHint, ImePurpose, ImeRequest, ImeRequestData,
        ImeSurroundingText, Theme, Window,
    },
};

#[derive(Default)]
pub(super) struct Clipboard(Option<arboard::Clipboard>);
impl Clipboard {
    fn open(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.0.is_none() {
            match arboard::Clipboard::new() {
                Ok(clipboard) => self.0 = Some(clipboard),
                Err(error) => eprintln!("Clipboard unavailable: {error}"),
            }
        }
        self.0.as_mut()
    }
}
impl input::Clipboard for Clipboard {
    fn write(&mut self, text: String) -> bool {
        self.open()
            .is_some_and(|clipboard| clipboard.set_text(text).is_ok())
    }
    fn read(&mut self) -> Option<String> {
        self.open()?.get_text().ok()
    }
}

pub(in crate::app) struct Desktop<'a>(pub(in crate::app) &'a dyn Window);

pub(super) fn theme(window: &dyn Window) -> Option<bool> {
    window.theme().map(|t| t == Theme::Dark)
}
impl Host for Desktop<'_> {
    fn scale_factor(&self) -> f64 {
        self.0.scale_factor()
    }
    fn viewport(&self) -> Viewport {
        let size = self.0.surface_size();
        Viewport {
            size: (size.width, size.height),
            scale: self.scale_factor(),
        }
    }
    fn emit(&self, action: HostAction) {
        let request = match action {
            HostAction::Window { .. } => unreachable!("desktop drains window commands directly"),
            HostAction::SetCursor(cursor) => {
                let icon: CursorIcon = cursor.name().parse().expect("supported cursor");
                self.0.set_cursor(icon.into());
                return;
            }
            HostAction::DisableTextInput => ImeRequest::Disable,
            HostAction::SyncTextInput(state) => {
                let mut data = ImeRequestData::default();
                if let Some(rect) = state.area {
                    data = data.with_cursor_area(
                        PhysicalPosition::new(rect.x0.round() as i32, rect.y0.round() as i32)
                            .into(),
                        PhysicalSize::new(
                            rect.width().ceil().max(1.0) as u32,
                            rect.height().ceil().max(1.0) as u32,
                        )
                        .into(),
                    );
                }
                let mut capabilities = ImeCapabilities::new()
                    .with_cursor_area()
                    .with_hint_and_purpose();
                if let Some(context) = state.surrounding {
                    capabilities = capabilities.with_surrounding_text();
                    data = data.with_surrounding_text(
                        ImeSurroundingText::new(context.text, context.caret, context.anchor)
                            .expect("bounded UTF-8 selection"),
                    );
                }
                if let Some(mode) = state.enable {
                    let (hint, purpose) = match mode {
                        Mode::Text => (ImeHint::NONE, ImePurpose::Normal),
                        Mode::Multiline => (ImeHint::MULTILINE, ImePurpose::Normal),
                        Mode::Password => (
                            ImeHint::HIDDEN_TEXT | ImeHint::SENSITIVE_DATA,
                            ImePurpose::Password,
                        ),
                        Mode::Number => (ImeHint::NONE, ImePurpose::Number),
                    };
                    data = data.with_hint_and_purpose(hint, purpose);
                    ImeRequest::Enable(
                        ImeEnableRequest::new(capabilities, data).expect("complete IME request"),
                    )
                } else {
                    ImeRequest::Update(data)
                }
            }
        };
        // Keyboard text and dead keys still work on backends without IME.
        let _ = self.0.request_ime_update(request);
    }
}

macro_rules! key_names {
    ($($name:ident)*)=>{
        // Keep the legacy Hyper and Super chord names distinct from Meta.
        #[allow(deprecated)]
        fn name(key:keyboard::NamedKey)->&'static str {
            match key {$(keyboard::NamedKey::$name=>stringify!($name),)* _=>"Unidentified"}
        }
    };
}
input::named_keys!(key_names);

fn key(key: &keyboard::Key) -> Key<'_> {
    match key {
        keyboard::Key::Named(named) => Key::Named(name(*named)),
        keyboard::Key::Character(text) => Key::Character(text),
        keyboard::Key::Dead(ch) => Key::Dead(*ch),
        keyboard::Key::Unidentified(_) => Key::Named("Unidentified"),
    }
}

fn location(value: keyboard::KeyLocation) -> KeyLocation {
    match value {
        keyboard::KeyLocation::Standard => KeyLocation::Standard,
        keyboard::KeyLocation::Left => KeyLocation::Left,
        keyboard::KeyLocation::Right => KeyLocation::Right,
        keyboard::KeyLocation::Numpad => KeyLocation::Numpad,
    }
}

fn modifiers(event: event::Modifiers) -> InputEvent<'static> {
    fn side(active: bool, state: keyboard::ModifiersKeyState) -> Option<bool> {
        if !active {
            Some(false)
        } else {
            // Both sides can be held; knowing one is down doesn't rule out the other.
            (state == keyboard::ModifiersKeyState::Pressed).then_some(true)
        }
    }
    let state = event.state();
    let modifiers = Modifiers {
        control: state.control_key(),
        shift: state.shift_key(),
        alt: state.alt_key(),
        meta: state.meta_key(),
    };
    let sides = ModifierSides {
        left_control: side(modifiers.control, event.lcontrol_state()),
        right_control: side(modifiers.control, event.rcontrol_state()),
        left_shift: side(modifiers.shift, event.lshift_state()),
        right_shift: side(modifiers.shift, event.rshift_state()),
        left_alt: side(modifiers.alt, event.lalt_state()),
        right_alt: side(modifiers.alt, event.ralt_state()),
        left_meta: side(modifiers.meta, event.lsuper_state()),
        right_meta: side(modifiers.meta, event.rsuper_state()),
    };
    InputEvent::PlatformModifiers {
        modifiers,
        details: ModifierDetails {
            sides,
            ..Default::default()
        },
    }
}

// Identity is local to a surface. Keep native scan codes disjoint from known keys.
fn physical(key: PhysicalKey) -> KeyCode {
    let (tag, code) = match key {
        PhysicalKey::Code(code) => (0, code as u32),
        PhysicalKey::Unidentified(code) => match code {
            NativeKeyCode::Android(n) => (1, n),
            NativeKeyCode::MacOS(n) => (2, n.into()),
            NativeKeyCode::Windows(n) => (3, n.into()),
            NativeKeyCode::Xkb(n) => (4, n),
            NativeKeyCode::Ohos(n) => (5, n),
            _ => (6, 0),
        },
    };
    KeyCode((tag << 32) | u64::from(code))
}
fn state(value: event::ElementState) -> ElementState {
    match value {
        event::ElementState::Pressed => ElementState::Pressed,
        event::ElementState::Released => ElementState::Released,
    }
}
fn point(p: PhysicalPosition<f64>) -> Point {
    Point::new(p.x, p.y)
}
fn touch(id: event::FingerId) -> PointerKind {
    PointerKind::Touch(PointerId(id.into_raw()))
}

pub(super) fn event(
    input: &mut Input,
    app: &mut App,
    window: &dyn Window,
    event: WindowEvent,
) -> Result<EventOutcome> {
    let code;
    let event = match event {
        WindowEvent::SurfaceResized(size) => InputEvent::SurfaceResized((size.width, size.height)),
        WindowEvent::ScaleFactorChanged { .. } => InputEvent::ScaleFactorChanged,
        WindowEvent::ThemeChanged(theme) => InputEvent::ThemeChanged(theme == Theme::Dark),
        WindowEvent::Focused(active) => InputEvent::Focused(active),
        WindowEvent::ModifiersChanged(event) => modifiers(event),
        WindowEvent::KeyboardInput {
            ref event,
            is_synthetic: false,
            ..
        } => {
            let raw = KeyEvent {
                physical_key: physical(event.physical_key),
                logical_key: key(&event.logical_key),
                key_without_modifiers: key(&event.key_without_modifiers),
                location: location(event.location),
                text_with_all_modifiers: event.text_with_all_modifiers.as_deref(),
                text: event.text.as_deref(),
                state: state(event.state),
                repeat: event.repeat,
            };
            if app.scene.surface_indices.is_empty() {
                InputEvent::KeyboardInput(raw)
            } else {
                code = match event.physical_key {
                    PhysicalKey::Code(key) => format!("{key:?}"),
                    PhysicalKey::Unidentified(key) => format!("{key:?}"),
                };
                InputEvent::PlatformKey {
                    code: &code,
                    text: raw.text,
                    event: raw,
                }
            }
        }
        WindowEvent::Ime(ime) => InputEvent::Composition(match ime {
            Ime::Enabled => CompositionEvent::Enabled,
            Ime::Disabled => CompositionEvent::Disabled,
            Ime::Commit(text) => CompositionEvent::Commit(text),
            Ime::Preedit(text, cursor) => CompositionEvent::Preedit(text, cursor),
            Ime::DeleteSurrounding {
                before_bytes,
                after_bytes,
            } => CompositionEvent::DeleteSurrounding {
                before_bytes,
                after_bytes,
            },
        }),
        WindowEvent::PointerEntered {
            primary: true,
            position,
            ..
        } => InputEvent::PointerEntered {
            position: point(position),
        },
        WindowEvent::PointerMoved {
            primary: true,
            position,
            source,
            ..
        } => InputEvent::PointerMoved {
            position: point(position),
            kind: match source {
                PointerSource::Touch { finger_id, .. } => touch(finger_id),
                _ => PointerKind::Mouse,
            },
        },
        WindowEvent::PointerLeft {
            primary: true,
            position,
            kind,
            ..
        } => InputEvent::PointerLeft {
            position: position.map(point),
            kind: match kind {
                event::PointerKind::Touch(id) => touch(id),
                _ => PointerKind::Mouse,
            },
        },
        WindowEvent::PointerButton {
            primary: true,
            button,
            position,
            state: button_state,
            ..
        } => {
            let kind = match &button {
                ButtonSource::Touch { finger_id, .. } => touch(*finger_id),
                _ => PointerKind::Mouse,
            };
            let button = match button.mouse_button() {
                Some(event::MouseButton::Left) => MouseButton::Left,
                Some(event::MouseButton::Right) => MouseButton::Right,
                Some(event::MouseButton::Middle) => MouseButton::Other(1),
                Some(event::MouseButton::Back) => MouseButton::Other(3),
                Some(event::MouseButton::Forward) => MouseButton::Other(4),
                Some(other) => MouseButton::Other(other as u8),
                None => return Ok(EventOutcome::default()),
            };
            InputEvent::PointerButton {
                position: point(position),
                kind,
                button,
                state: state(button_state),
            }
        }
        WindowEvent::MouseWheel { delta, phase, .. } => InputEvent::Wheel {
            delta: match delta {
                event::MouseScrollDelta::LineDelta(x, y) => WheelDelta::LineDelta(x, y),
                event::MouseScrollDelta::PixelDelta(p) => WheelDelta::PixelDelta(point(p)),
                _ => return Ok(EventOutcome::default()),
            },
            phase: match phase {
                TouchPhase::Started => WheelPhase::Started,
                TouchPhase::Moved => WheelPhase::Moved,
                TouchPhase::Ended => WheelPhase::Ended,
                TouchPhase::Cancelled => WheelPhase::Cancelled,
            },
        },
        WindowEvent::PinchGesture {
            delta,
            phase: TouchPhase::Started | TouchPhase::Moved,
            ..
        } => InputEvent::Pinch(delta),
        _ => return Ok(EventOutcome::default()),
    };
    input.event(app, &Desktop(window), event)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dead_key_and_location() {
        assert_eq!(key(&keyboard::Key::Dead(Some('~'))), Key::Dead(Some('~')));
        use keyboard::KeyLocation as Native;
        assert_eq!(location(Native::Standard), KeyLocation::Standard);
        assert_eq!(location(Native::Left), KeyLocation::Left);
        assert_eq!(location(Native::Right), KeyLocation::Right);
        assert_eq!(location(Native::Numpad), KeyLocation::Numpad);
    }

    #[test]
    fn unknown_side_is_not_a_release_while_modifier_is_active() {
        use keyboard::{ModifiersKeys as Keys, ModifiersState as State};
        let event = event::Modifiers::new(
            State::CONTROL | State::SHIFT | State::META,
            Keys::LCONTROL | Keys::LSHIFT | Keys::RSHIFT | Keys::RMETA,
        );
        let InputEvent::PlatformModifiers { details, .. } = modifiers(event) else {
            panic!()
        };
        assert_eq!(
            details,
            ModifierDetails {
                sides: ModifierSides {
                    left_control: Some(true),
                    right_control: None,
                    left_shift: Some(true),
                    right_shift: Some(true),
                    left_alt: Some(false),
                    right_alt: Some(false),
                    left_meta: None,
                    right_meta: Some(true),
                },
                caps_lock: None,
                num_lock: None,
            }
        );
    }
}
