use std::collections::HashMap;

use anyhow::{Result, bail};
use winit::cursor::CursorIcon;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::keyboard::{ModifiersState, PhysicalKey};
use winit::window::{Theme, Window};

use super::editor::{Edit, Editor, Mode};
use super::focus::{self, Focus};
use super::pointer::Pointer;
use crate::app::{App, Kind, NodeId, Scene};

mod drag;
mod ime;
mod keyboard;
mod playback;
mod pointer;
#[cfg(test)]
mod tests;

use ime::ImeState;
use playback::PlaybackInput;
use pointer::ScrollbarDrag;

#[derive(Default)]
pub(in crate::app) struct Input {
    pub(super) active: bool,
    pointer: Pointer,
    drag_scroll: Option<drag::EdgeScroll>,
    scrollbar_hover: Option<(NodeId, bool)>,
    scrollbar_drag: Option<ScrollbarDrag>,
    cursor: CursorIcon,
    modifiers: ModifiersState,
    intercepted: Vec<PhysicalKey>,
    focus: Focus,
    announced_focus: Option<NodeId>,
    reveal: bool,
    ime: ImeState,
    editors: HashMap<NodeId, Editor>,
    clipboard: keyboard::Clipboard,
    size: Option<(u32, u32)>,
    playback: Option<PlaybackInput>,
    silent_hover: bool,
}

impl Input {
    pub(super) fn remount(
        &mut self,
        app: &mut App,
        window: &dyn Window,
        reason: crate::app::Remount,
    ) {
        // Node IDs belong to the old VM. A preserved model must not receive
        // synthetic focus or hover messages just because the view recompiled.
        self.ime.reset(app, window);
        self.clear_scrollbar(app);
        self.pointer.pressed.clear();
        self.clear_drag(app);
        self.pointer.wheel = None;
        self.pointer.reset_click();
        self.pointer.hover = None;
        self.pointer.hit = None;
        self.editors.clear();
        self.announced_focus = None;
        self.silent_hover = matches!(reason, crate::app::Remount::Preserve);
        if self.silent_hover {
            app.focused = self.focus.reconcile(&app.scene, &app.painter, app.focused);
            self.announced_focus = app.focused.filter(|_| self.active);
            self.reveal = app.focused.is_some();
            app.window_theme = window.theme().map(|theme| theme == Theme::Dark);
            if let Some(dark) = app.preferences.color_scheme.or(app.window_theme) {
                app.theme = Some(dark);
                app.painter.set_system_dark(dark);
            }
        } else {
            self.focus = Focus::default();
        }
    }

    pub(super) fn open(&mut self, app: &mut App, window: &dyn Window) -> Result<()> {
        self.size = None;
        self.active = window.has_focus();
        app.window_theme = window.theme().map(|theme| theme == Theme::Dark);
        if let Some(dark) = app.preferences.color_scheme.or(app.window_theme) {
            app.apply_theme(dark)?;
        }
        app.event("open", "")?;
        self.resize(app, window, window.surface_size())?;
        app.event("focus", if self.active { "true" } else { "false" })?;
        self.settle(app, window)?;
        Ok(())
    }

    pub(super) fn event(
        &mut self,
        app: &mut App,
        window: &dyn Window,
        event: WindowEvent,
    ) -> Result<bool> {
        if app.tools.paused() {
            return self.playback_event(app, window, event);
        }
        self.restore_playback(app, window)?;
        let changed = match event {
            WindowEvent::SurfaceResized(size) => {
                self.resize(app, window, size)?;
                true
            }
            WindowEvent::ScaleFactorChanged { .. } => true,
            WindowEvent::ThemeChanged(theme) => self.theme(app, theme)?,
            WindowEvent::Focused(active) => self.window_focus(app, window, active)?,
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                false
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => self.key(app, Some(window), &event)?,
            WindowEvent::Ime(event) => self.ime_event(app, event)?,
            event => return self.pointer_event(app, window, event),
        };
        self.finish_event(app, window, changed)
    }

    fn finish_event(&mut self, app: &mut App, window: &dyn Window, changed: bool) -> Result<bool> {
        let changed = self.settle(app, window)? || changed;
        self.sync_cursor(app, window);
        Ok(changed)
    }

    pub(super) fn window_focus(
        &mut self,
        app: &mut App,
        window: &dyn Window,
        active: bool,
    ) -> Result<bool> {
        if app.tools.paused() {
            let playback = self.playback_input();
            if active == playback.active {
                return Ok(false);
            }
            playback.active = active;
            if !active {
                playback.lost_focus = true;
                playback.position = None;
                playback.modifiers = ModifiersState::empty();
                self.pointer.wheel = None;
                self.intercepted.clear();
            }
            return Ok(true);
        }
        self.restore_playback(app, window)?;
        self.set_window_focus(app, active, window.scale_factor())
    }

    fn set_window_focus(&mut self, app: &mut App, active: bool, scale: f64) -> Result<bool> {
        if active == self.active {
            return Ok(false);
        }
        self.active = active;
        if !active {
            self.cancel_pointer(app, scale)?;
            self.update_hover(app, None, scale)?;
            self.modifiers = ModifiersState::empty();
            self.intercepted.clear();
        }
        app.event("focus", if active { "true" } else { "false" })?;
        Ok(true)
    }

    fn resize(
        &mut self,
        app: &mut App,
        window: &dyn Window,
        size: PhysicalSize<u32>,
    ) -> Result<()> {
        let size = logical_size(size, window.scale_factor());
        if self.size != Some(size) {
            self.size = Some(size);
            app.event("resize", &format!("{},{}", size.0, size.1))?;
        }
        Ok(())
    }

    fn theme(&mut self, app: &mut App, theme: Theme) -> Result<bool> {
        let dark = theme == Theme::Dark;
        app.window_theme = Some(dark);
        app.apply_theme(dark)
    }

    pub(super) fn prepare_frame(&mut self, app: &mut App, window: &dyn Window) -> Result<()> {
        if app.tools.paused() {
            self.playback_input();
            self.clear_drag(app);
            prepare(app, window, self.active);
            return Ok(());
        }
        self.restore_playback(app, window)?;
        self.resize(app, window, window.surface_size())?;
        if app.effects.has_scrolls() {
            self.settle_focus(app, Some(window))?;
        }
        prepare(app, window, self.active);
        self.post_layout(app);
        if self.silent_hover {
            self.hit_hover(app, self.pointer.position);
        } else {
            self.update_hover(app, self.pointer.position, window.scale_factor())?;
        }
        self.settle_focus(app, Some(window))?;
        prepare(app, window, self.active);
        if self.post_layout(app) {
            // Hover/focus handlers may have scrolled again. Refresh the hit
            // without recursively dispatching another round of handlers.
            self.hit_hover(app, self.pointer.position);
            if app.scene.has_anchors {
                self.settle_focus(app, Some(window))?;
            }
        }
        self.sync_drag(app);
        self.sync_cursor(app, window);
        self.sync_ime(app, window);
        Ok(())
    }

    fn post_layout(&mut self, app: &mut App) -> bool {
        if std::mem::take(&mut self.reveal)
            && let Some(id) = app.focused
        {
            app.painter.reveal(id);
        }
        app.apply_scrolls()
    }

    pub(super) fn settle(&mut self, app: &mut App, window: &dyn Window) -> Result<bool> {
        if app.tools.paused() {
            self.playback_input();
            return Ok(false);
        }
        self.restore_playback(app, window)?;
        let changed = self.settle_focus(app, Some(window))?;
        self.sync_ime(app, window);
        Ok(changed)
    }

    fn settle_focus(&mut self, app: &mut App, window: Option<&dyn Window>) -> Result<bool> {
        let previous = self.announced_focus;
        let mut visited = Vec::new();
        let mut cancelled = false;
        let scale = window.map_or(1.0, |w| w.scale_factor());
        loop {
            // Focus and cancellation handlers can themselves unmount controls.
            if app.scene.has_anchors {
                prepare_pointer(app, window, self.active);
                if app
                    .hovered
                    .is_some_and(|id| app.painter.is_overlay_hidden(id))
                {
                    self.hit_hover(app, self.pointer.position);
                }
            }
            if self.reconcile_pointer(app, scale)? {
                cancelled = true;
                continue;
            }
            let next = self.focus.reconcile(&app.scene, &app.painter, app.focused);
            app.focused = next;
            let next = next.filter(|_| self.active);
            if next == self.announced_focus {
                break;
            }
            if let Some(old) = self.announced_focus.take() {
                if let Some(editor) = self.editors.get_mut(&old) {
                    editor.end_group();
                }
                if let Some(window) = window {
                    self.ime.reset(app, window);
                } else {
                    self.ime = ImeState::default();
                    app.painter.clear_preedit();
                }
                app.dispatch(old, "blur", "")?;
            } else if let Some(id) = next {
                if visited.contains(&id) {
                    bail!("focus handlers repeatedly refocus the same controls");
                }
                visited.push(id);
                self.announced_focus = next;
                self.reveal = true;
                app.dispatch(id, "focus", "")?;
            }
        }
        self.editors.retain(|&id, _| {
            app.scene
                .node(id)
                .is_some_and(|node| node.supports_selection())
        });
        if let Some(id) = app.focused {
            self.sync_editor(app, id);
        }
        let previous_press = app.pressed;
        self.update_pressed(app);
        Ok(cancelled || previous != self.announced_focus || previous_press != app.pressed)
    }

    pub(in crate::app) fn headless() -> Self {
        Self {
            active: true,
            clipboard: keyboard::Clipboard::Memory(None),
            ..Self::default()
        }
    }

    pub(in crate::app) fn settle_headless(&mut self, app: &mut App) -> Result<()> {
        if !app.tools.paused() {
            self.settle_focus(app, None)?;
            if self.reveal || app.effects.has_scrolls() {
                prepare_pointer(app, None, true);
                if self.post_layout(app) {
                    self.hit_hover(app, self.pointer.position);
                    if app.scene.has_anchors {
                        self.settle_focus(app, None)?;
                    }
                }
            }
        }
        Ok(())
    }

    pub(in crate::app) fn focus_headless(
        &mut self,
        app: &mut App,
        target: Option<NodeId>,
    ) -> Result<()> {
        if app.scene.has_anchors {
            prepare_pointer(app, None, self.active);
        }
        if let Some(id) = target
            && !focus::can_focus(&app.scene, &app.painter, id)
        {
            bail!("focus target is not available");
        }
        self.request_focus(app, target);
        self.settle_headless(app)
    }

    pub(in crate::app) fn selection(&self, app: &App, id: NodeId) -> Option<(usize, usize)> {
        let node = app.scene.node(id)?;
        node.supports_selection().then_some(())?;
        if super::super::access::is_private(&app.scene, id) {
            return None;
        }
        let end = node.text.len();
        Some(
            self.editors
                .get(&id)
                .filter(|e| e.text() == node.text)
                .map_or((end, end), Editor::selection),
        )
    }

    pub(in crate::app) fn fill(&mut self, app: &mut App, id: NodeId, value: &str) -> Result<()> {
        if !app.scene.node(id).is_some_and(|node| node.input.is_some()) {
            bail!("stale input target");
        }
        self.edit(app, id, |editor, mode| editor.fill(value, mode))?;
        Ok(())
    }

    fn request_focus(&mut self, app: &mut App, target: Option<NodeId>) {
        self.focus.set(&app.scene, &app.painter, target);
        app.focused = self.focus.current;
    }

    pub(in crate::app) fn access_focus(
        &mut self,
        app: &mut App,
        id: NodeId,
        window: &dyn Window,
    ) -> Result<bool> {
        if app.tools.paused() || !focus::can_focus(&app.scene, &app.painter, id) {
            return Ok(false);
        }
        app.painter.set_focus_visible(true);
        self.request_focus(app, Some(id));
        self.settle(app, window)?;
        Ok(true)
    }

    pub(in crate::app) fn access_blur(
        &mut self,
        app: &mut App,
        id: NodeId,
        window: &dyn Window,
    ) -> Result<bool> {
        if app.tools.paused() || app.focused != Some(id) {
            return Ok(false);
        }
        self.request_focus(app, None);
        self.settle(app, window)?;
        Ok(true)
    }

    pub(in crate::app) fn access_selection(
        &mut self,
        app: &mut App,
        id: NodeId,
        anchor: usize,
        caret: usize,
    ) -> Result<bool> {
        let mut changed = false;
        self.edit(app, id, |editor, mode| {
            if mode != Mode::Password {
                let previous = editor.selection();
                editor.place(anchor, false);
                editor.place(caret, true);
                changed = editor.selection() != previous;
            }
            false
        })?;
        self.reveal |= changed && app.focused == Some(id);
        Ok(changed)
    }

    pub(in crate::app) fn access_set_value(
        &mut self,
        app: &mut App,
        id: NodeId,
        value: &str,
    ) -> Result<bool> {
        self.access_edit(app, id, value, true)
    }

    pub(in crate::app) fn access_replace(
        &mut self,
        app: &mut App,
        id: NodeId,
        value: &str,
    ) -> Result<bool> {
        self.access_edit(app, id, value, false)
    }

    fn access_edit(&mut self, app: &mut App, id: NodeId, value: &str, all: bool) -> Result<bool> {
        if !app.scene.node(id).is_some_and(|node| node.input.is_some()) {
            return Ok(false);
        }
        self.edit(app, id, |editor, mode| {
            if mode == Mode::Password {
                return false;
            }
            if all {
                editor.fill(value, mode)
            } else if value.is_empty() {
                editor.cut_selection(mode)
            } else {
                editor.insert(value, mode, Edit::Separate)
            }
        })
    }
}

fn has_handler(scene: &Scene, id: NodeId, name: &str) -> bool {
    focus::ancestors(scene, id).any(|node| {
        node.attrs
            .handlers
            .iter()
            .any(|handler| handler.name == name)
    })
}

fn logical_size(size: PhysicalSize<u32>, scale: f64) -> (u32, u32) {
    let size = size.to_logical::<u32>(scale);
    (size.width, size.height)
}

pub(in crate::app) fn activate(app: &mut App, id: NodeId, name: &str, data: &str) -> Result<()> {
    if !app.dispatch(id, name, data)?
        && !app.scene.blocked(id)
        && app.scene.node(id).is_some_and(|node| {
            node.click.is_some() && (node.kind != Kind::Input || name == "submit")
        })
    {
        app.activate(id)?;
    }
    Ok(())
}

pub(super) fn prepare(app: &mut App, window: &dyn Window, active: bool) {
    prepare_pointer(app, Some(window), active);
}

fn prepare_pointer(app: &mut App, window: Option<&dyn Window>, active: bool) {
    let (size, scale) = window.map_or((app.size, 1.0), |window| {
        let size = window.surface_size();
        ((size.width, size.height), window.scale_factor())
    });
    app.painter.set_hover(app.hovered);
    app.painter.set_focus(app.focused.filter(|_| active));
    app.painter.prepare(&app.scene, size, scale);
}
