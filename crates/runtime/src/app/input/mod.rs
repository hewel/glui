use std::collections::HashMap;

use anyhow::{Result, bail};

use self::editor::{Edit, Editor};
use crate::app::{App, Kind, NodeId, Scene};
use focus::Focus;
use state::{Pointer, Position};

mod drag;
mod editor;
pub(super) mod focus;
mod protocol;
mod state;
pub(super) use editor::Mode;
pub(super) use keyboard::Clipboard;
pub(super) use protocol::*;
#[cfg(test)]
mod fixture;
#[cfg(test)]
pub(super) use fixture::editor_package;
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
    cursor: Cursor,
    modifiers: Modifiers,
    intercepted: Vec<KeyCode>,
    focus: Focus,
    announced_focus: Option<NodeId>,
    reveal: bool,
    ime: ImeState,
    editors: HashMap<NodeId, Editor>,
    clipboard: keyboard::Backend,
    mac: bool,
    size: Option<(u32, u32)>,
    playback: Option<PlaybackInput>,
    silent_hover: bool,
}

impl Input {
    pub(super) fn new(clipboard: Box<dyn Clipboard>, mac: bool) -> Self {
        Self {
            clipboard: keyboard::Backend::External(clipboard),
            mac,
            ..Self::default()
        }
    }
    pub(super) fn remount(
        &mut self,
        app: &mut App,
        host: &dyn Host,
        reason: crate::app::Remount,
        theme: Option<bool>,
    ) {
        // Node IDs belong to the old VM. A preserved model must not receive
        // synthetic focus or hover messages just because the view recompiled.
        self.ime.reset(app, host);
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
            app.window_theme = theme;
            if let Some(dark) = app.preferences.color_scheme.or(app.window_theme) {
                app.theme = Some(dark);
                app.painter.set_system_dark(dark);
            }
        } else {
            self.focus = Focus::default();
        }
    }

    pub(super) fn open(
        &mut self,
        app: &mut App,
        host: &dyn Host,
        active: bool,
        theme: Option<bool>,
    ) -> Result<()> {
        self.size = None;
        self.active = active;
        app.window_theme = theme;
        if let Some(dark) = app.preferences.color_scheme.or(app.window_theme) {
            app.apply_theme(dark)?;
        }
        app.event("open", "")?;
        self.resize(app, host, host.viewport().size)?;
        app.event("focus", if self.active { "true" } else { "false" })?;
        self.settle(app, host)?;
        Ok(())
    }

    pub(super) fn event(
        &mut self,
        app: &mut App,
        host: &dyn Host,
        event: InputEvent<'_>,
    ) -> Result<EventOutcome> {
        if app.tools.paused() {
            return self.playback_event(app, host, event);
        }
        self.restore_playback(app, host)?;
        let changed = match event {
            InputEvent::SurfaceResized(size) => {
                self.resize(app, host, size)?;
                true
            }
            InputEvent::ScaleFactorChanged => true,
            InputEvent::ThemeChanged(theme) => self.theme(app, theme)?,
            InputEvent::Focused(active) => self.window_focus(app, host, active)?,
            InputEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers;
                false
            }
            InputEvent::KeyboardInput(event) => {
                let outcome = self.key(app, Some(host), &event)?;
                return self.finish_event(app, host, outcome);
            }
            InputEvent::Edit(command) => {
                let outcome = self.edit_command(app, command)?;
                return self.finish_event(app, host, outcome);
            }
            InputEvent::Composition(event) => {
                let changed = self.ime_event(app, event)?;
                return self.finish_event(app, host, EventOutcome::new(changed, changed));
            }
            event => return self.pointer_event(app, host, event),
        };
        self.finish_event(app, host, EventOutcome::new(changed, false))
    }

    fn finish_event(
        &mut self,
        app: &mut App,
        host: &dyn Host,
        mut outcome: EventOutcome,
    ) -> Result<EventOutcome> {
        outcome.changed |= self.settle(app, host)?;
        self.sync_cursor(app, host);
        Ok(outcome)
    }

    pub(super) fn window_focus(
        &mut self,
        app: &mut App,
        host: &dyn Host,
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
                playback.modifiers = Modifiers::default();
                self.pointer.wheel = None;
                self.intercepted.clear();
            }
            return Ok(true);
        }
        self.restore_playback(app, host)?;
        self.set_window_focus(app, active, host.scale_factor())
    }

    fn set_window_focus(&mut self, app: &mut App, active: bool, scale: f64) -> Result<bool> {
        if active == self.active {
            return Ok(false);
        }
        self.active = active;
        if !active {
            self.cancel_pointer(app, scale)?;
            self.update_hover(app, None, scale)?;
            self.modifiers = Modifiers::default();
            self.intercepted.clear();
        }
        app.event("focus", if active { "true" } else { "false" })?;
        Ok(true)
    }

    fn resize(&mut self, app: &mut App, host: &dyn Host, size: (u32, u32)) -> Result<()> {
        let size = logical_size(size, host.scale_factor());
        if self.size != Some(size) {
            self.size = Some(size);
            app.event("resize", &format!("{},{}", size.0, size.1))?;
        }
        Ok(())
    }

    fn theme(&mut self, app: &mut App, dark: bool) -> Result<bool> {
        app.window_theme = Some(dark);
        app.apply_theme(dark)
    }

    pub(super) fn prepare_frame(&mut self, app: &mut App, host: &dyn Host) -> Result<()> {
        if app.tools.paused() {
            self.playback_input();
            self.clear_drag(app);
            prepare(app, host, self.active);
            return Ok(());
        }
        self.restore_playback(app, host)?;
        self.resize(app, host, host.viewport().size)?;
        if app.effects.has_scrolls() {
            self.settle_focus(app, Some(host))?;
        }
        prepare(app, host, self.active);
        self.post_layout(app);
        if self.silent_hover {
            self.hit_hover(app, self.pointer.position);
        } else {
            self.update_hover(app, self.pointer.position, host.scale_factor())?;
        }
        self.settle_focus(app, Some(host))?;
        prepare(app, host, self.active);
        if self.post_layout(app) {
            // Hover/focus handlers may have scrolled again. Refresh the hit
            // without recursively dispatching another round of handlers.
            self.hit_hover(app, self.pointer.position);
            if app.scene.has_anchors {
                self.settle_focus(app, Some(host))?;
            }
        }
        self.sync_drag(app);
        self.sync_cursor(app, host);
        self.sync_ime(app, host);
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

    pub(super) fn settle(&mut self, app: &mut App, host: &dyn Host) -> Result<bool> {
        if app.tools.paused() {
            self.playback_input();
            return Ok(false);
        }
        self.restore_playback(app, host)?;
        let changed = self.settle_focus(app, Some(host))?;
        self.sync_ime(app, host);
        Ok(changed)
    }

    fn settle_focus(&mut self, app: &mut App, host: Option<&dyn Host>) -> Result<bool> {
        let previous = self.announced_focus;
        let mut visited = Vec::new();
        let mut cancelled = false;
        let scale = host.map_or(1.0, |w| w.scale_factor());
        loop {
            // Focus and cancellation handlers can themselves unmount controls.
            if app.scene.has_anchors {
                prepare_pointer(app, host, self.active);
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
                if let Some(host) = host {
                    self.ime.reset(app, host);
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
        if crate::app::access::is_private(&app.scene, id) {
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
        host: &dyn Host,
    ) -> Result<bool> {
        if app.tools.paused() || !focus::can_focus(&app.scene, &app.painter, id) {
            return Ok(false);
        }
        app.painter.set_focus_visible(true);
        self.request_focus(app, Some(id));
        self.settle(app, host)?;
        Ok(true)
    }

    pub(in crate::app) fn access_blur(
        &mut self,
        app: &mut App,
        id: NodeId,
        host: &dyn Host,
    ) -> Result<bool> {
        if app.tools.paused() || app.focused != Some(id) {
            return Ok(false);
        }
        self.request_focus(app, None);
        self.settle(app, host)?;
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

fn logical_size(size: (u32, u32), scale: f64) -> (u32, u32) {
    (
        (f64::from(size.0) / scale).round() as u32,
        (f64::from(size.1) / scale).round() as u32,
    )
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

pub(super) fn prepare(app: &mut App, host: &dyn Host, active: bool) {
    prepare_pointer(app, Some(host), active);
}

fn prepare_pointer(app: &mut App, host: Option<&dyn Host>, active: bool) {
    let (size, scale) = host.map_or((app.size, 1.0), |host| {
        let viewport = host.viewport();
        (viewport.size, viewport.scale)
    });
    app.painter.set_hover(app.hovered);
    app.painter.set_focus(app.focused.filter(|_| active));
    app.painter.prepare(&app.scene, size, scale);
}
