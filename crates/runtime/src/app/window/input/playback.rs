use super::super::pointer::Position;
use super::pointer::pointer_button_id;
use super::{Input, logical_size};
use crate::app::App;
use anyhow::Result;
use winit::event::{FingerId, MouseButton, PointerKind, WindowEvent};
use winit::keyboard::ModifiersState;
use winit::window::{Theme, Window};

#[derive(Default)]
pub(super) struct PlaybackInput {
    pub(super) position: Option<Position>,
    pub(super) active: bool,
    pub(super) modifiers: ModifiersState,
    pub(super) lost_focus: bool,
    buttons_changed: bool,
    released: Vec<(MouseButton, Option<FingerId>)>,
    ime_changed: bool,
    resized: bool,
    theme: Option<Theme>,
}

impl Input {
    pub(super) fn playback_input(&mut self) -> &mut PlaybackInput {
        self.playback.get_or_insert_with(|| PlaybackInput {
            position: self.pointer.position,
            active: self.active,
            modifiers: self.modifiers,
            ..PlaybackInput::default()
        })
    }

    pub(super) fn playback_event(
        &mut self,
        app: &mut App,
        window: &dyn Window,
        event: WindowEvent,
    ) -> Result<bool> {
        self.playback_input();
        match event {
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => {
                let changed = self.key(app, Some(window), &event)?;
                if !app.tools.paused() {
                    self.restore_playback(app, window)?;
                }
                return Ok(changed);
            }
            WindowEvent::Focused(active) => return self.window_focus(app, window, active),
            WindowEvent::SurfaceResized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.playback_input().resized = true;
                return Ok(true);
            }
            WindowEvent::ThemeChanged(theme) => self.playback_input().theme = Some(theme),
            WindowEvent::ModifiersChanged(modifiers) => {
                self.playback_input().modifiers = modifiers.state();
            }
            WindowEvent::PointerEntered {
                primary: true,
                position,
                ..
            }
            | WindowEvent::PointerMoved {
                primary: true,
                position,
                ..
            } => {
                self.playback_input().position = Some(position);
            }
            WindowEvent::PointerLeft {
                primary: true,
                kind,
                ..
            } => {
                self.playback_input().position = None;
                if let PointerKind::Touch(finger) = kind {
                    self.playback_button(MouseButton::Left, Some(finger));
                }
            }
            WindowEvent::PointerButton {
                primary: true,
                button,
                position,
                ..
            } => {
                self.playback_input().position = Some(position);
                if let Some((button, finger)) = pointer_button_id(button) {
                    self.playback_button(button, finger);
                }
            }
            WindowEvent::Ime(_) => self.playback_input().ime_changed = true,
            _ => {}
        }
        Ok(false)
    }

    fn playback_button(&mut self, button: MouseButton, finger: Option<FingerId>) {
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

    pub(super) fn restore_playback(&mut self, app: &mut App, window: &dyn Window) -> Result<()> {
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
            self.pointer.reset_click();
        }
        self.update_pressed(app);
        if playback.lost_focus || playback.ime_changed {
            self.ime.reset(app, window);
        }
        if playback.resized {
            self.size = Some(logical_size(window.surface_size(), window.scale_factor()));
        }
        if let Some(theme) = playback.theme {
            self.theme(app, theme)?;
        }
        Ok(())
    }
}
