use super::{
    EventOutcome, Host, Input, InputEvent, ModifierDetails, Modifiers, MouseButton, PointerId,
    PointerKind, Position, logical_size,
};
use crate::app::App;
use crate::app::AppBackend;
use anyhow::Result;

#[derive(Default)]
pub struct PlaybackInput {
    pub position: Option<Position>,
    pub active: bool,
    pub modifiers: Modifiers,
    pub modifier_details: ModifierDetails,
    pub lost_focus: bool,
    buttons_changed: bool,
    released: Vec<(MouseButton, Option<PointerId>)>,
    ime_changed: bool,
    resized: bool,
    theme: Option<bool>,
}

impl Input {
    pub fn playback_input(&mut self) -> &mut PlaybackInput {
        self.playback.get_or_insert_with(|| PlaybackInput {
            position: self.pointer.position,
            active: self.active,
            modifiers: self.modifiers,
            modifier_details: self.modifier_details,
            ..PlaybackInput::default()
        })
    }

    pub fn playback_event(
        &mut self,
        app: &mut App<impl AppBackend>,
        host: &dyn Host,
        event: InputEvent<'_>,
    ) -> Result<EventOutcome> {
        self.playback_input();
        match event {
            InputEvent::KeyboardInput(event) | InputEvent::PlatformKey { event, .. } => {
                let changed = self.key(app, Some(host), &event)?;
                if !app.tools.paused() {
                    self.restore_playback(app, host)?;
                }
                return Ok(changed);
            }
            InputEvent::Focused(active) => {
                return Ok(EventOutcome::new(
                    self.window_focus(app, host, active)?,
                    false,
                ));
            }
            InputEvent::SurfaceResized(_) | InputEvent::ScaleFactorChanged => {
                self.playback_input().resized = true;
                return Ok(EventOutcome::new(true, false));
            }
            InputEvent::ThemeChanged(theme) => self.playback_input().theme = Some(theme),
            InputEvent::ModifiersChanged(modifiers) => {
                let playback = self.playback_input();
                playback.modifiers = modifiers;
                playback.modifier_details = ModifierDetails::default();
            }
            InputEvent::PlatformModifiers { modifiers, details } => {
                let playback = self.playback_input();
                playback.modifiers = modifiers;
                playback.modifier_details = details;
            }
            InputEvent::PointerEntered { position, .. }
            | InputEvent::PointerMoved { position, .. } => {
                self.playback_input().position = Some(position);
            }
            InputEvent::PointerLeft { kind, .. } => {
                self.playback_input().position = None;
                if let PointerKind::Touch(finger) = kind {
                    self.playback_button(MouseButton::Left, Some(finger));
                }
            }
            InputEvent::PointerButton {
                button,
                kind,
                position,
                ..
            } => {
                self.playback_input().position = Some(position);
                self.playback_button(button, kind.finger());
            }
            InputEvent::Composition(_) => self.playback_input().ime_changed = true,
            _ => {}
        }
        Ok(EventOutcome::default())
    }

    fn playback_button(&mut self, button: MouseButton, finger: Option<PointerId>) {
        let was_captured = self
            .pointer
            .pressed
            .iter()
            .any(|press| press.is_button(button, finger));
        let playback = self.playback_input();
        playback.buttons_changed = true;
        if was_captured && !playback.released.contains(&(button, finger)) {
            playback.released.push((button, finger));
        }
    }

    pub fn restore_playback(
        &mut self,
        app: &mut App<impl AppBackend>,
        host: &dyn Host,
    ) -> Result<()> {
        let Some(playback) = self.playback.take() else {
            return Ok(());
        };
        // The live scene and announced targets are still valid. Reconcile
        // physical changes without replaying any interaction from playback.
        self.clear_scrollbar(app);
        let pointer_moved = self.pointer.position != playback.position;
        self.pointer.position = playback.position;
        self.silent_hover = true;
        self.active = playback.active;
        self.modifiers = playback.modifiers;
        self.modifier_details = playback.modifier_details;
        if !self.active {
            self.announced_focus = None;
        } else if playback.lost_focus {
            self.announced_focus = app.focused;
        }
        if playback.lost_focus || pointer_moved {
            self.pointer.pressed.clear();
        } else {
            for (button, finger) in playback.released {
                self.pointer.release(button, finger);
            }
        }
        if playback.lost_focus || pointer_moved || playback.buttons_changed {
            app.effects.surfaces.cancel_capture();
            self.surface_capture = None;
            self.held_buttons = 0;
            self.pointer.reset_click();
        }
        self.update_pressed(app);
        if playback.lost_focus || playback.ime_changed {
            self.ime.reset(app, host);
        }
        if playback.resized {
            self.size = Some(logical_size(host.viewport().size, host.scale_factor()));
        }
        if let Some(theme) = playback.theme {
            self.theme(app, theme)?;
        }
        Ok(())
    }
}
