use crate::app::AppBackend;
use std::borrow::Cow;
use std::collections::HashMap;

use anyhow::{Result, bail};

use self::editor::{Edit, Editor};
use crate::app::{App, Kind, NodeId, Scene};
use focus::Focus;
use state::{Pointer, Position};

mod drag;
pub mod editor;
pub mod focus;
pub mod protocol;
pub mod state;
pub use editor::Mode;
pub use keyboard::Clipboard;
pub use protocol::*;
#[cfg(any(test, feature = "test-support"))]
mod fixture;
#[cfg(any(test, feature = "test-support"))]
pub use fixture::editor_package;
pub mod ime;
pub mod keyboard;
mod playback;
mod pointer;
#[cfg(any(test, feature = "test-support"))]
pub mod surface_fixture;

use ime::ImeState;
use playback::PlaybackInput;
use pointer::ScrollbarDrag;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextEndpoint {
    pub node: NodeId,
    pub byte: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextRange {
    pub anchor: TextEndpoint,
    pub focus: TextEndpoint,
}

#[derive(Default)]
pub struct Input {
    pub active: bool,
    pub pointer: Pointer,
    pub drag_scroll: Option<drag::EdgeScroll>,
    pub scrollbar_hover: Option<(NodeId, bool)>,
    pub scrollbar_drag: Option<ScrollbarDrag>,
    pub cursor: Cursor,
    pub modifiers: Modifiers,
    pub modifier_details: ModifierDetails,
    owners: Vec<(KeyCode, keyboard::Owner)>,
    surface_capture: Option<crate::MountToken>,
    held_buttons: u32,
    pub focus: Focus,
    pub announced_focus: Option<NodeId>,
    outside_press: Option<NodeId>,
    pub reveal: bool,
    pub ime: ImeState,
    pub editors: HashMap<NodeId, Editor>,
    pub text_selection: Option<TextRange>,
    pub clipboard: keyboard::Backend,
    pub mac: bool,
    pub size: Option<(u32, u32)>,
    playback: Option<PlaybackInput>,
    silent_hover: bool,
}

impl Input {
    pub(crate) fn host_managed(mac: bool) -> Self {
        Self {
            clipboard: keyboard::Backend::HostManaged,
            mac,
            ..Self::default()
        }
    }

    pub fn new(clipboard: Box<dyn Clipboard>, mac: bool) -> Self {
        Self {
            clipboard: keyboard::Backend::External(clipboard),
            mac,
            ..Self::default()
        }
    }
    pub fn remount(
        &mut self,
        app: &mut App<impl AppBackend>,
        host: &dyn Host,
        reason: crate::app::Remount,
        theme: Option<bool>,
    ) {
        // Node IDs belong to the old VM. A preserved model must not receive
        // synthetic focus or hover messages just because the view recompiled.
        self.ime.reset(app, host);
        self.owners.clear();
        self.surface_capture = None;
        self.held_buttons = 0;
        self.clear_scrollbar(app);
        self.pointer.pressed.clear();
        self.pointer.consumed.clear();
        self.outside_press = None;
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

    pub fn open(
        &mut self,
        app: &mut App<impl AppBackend>,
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

    pub fn event(
        &mut self,
        app: &mut App<impl AppBackend>,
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
                self.update_modifiers(app, modifiers, ModifierDetails::default())
            }
            InputEvent::PlatformModifiers { modifiers, details } => {
                self.update_modifiers(app, modifiers, details)
            }
            InputEvent::PlatformKey { event, code, text } => {
                let outcome = self.route_key(app, Some(host), &event, Some(code), text)?;
                return self.finish_event(app, host, outcome);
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

    fn update_modifiers(
        &mut self,
        app: &mut App<impl AppBackend>,
        modifiers: Modifiers,
        details: ModifierDetails,
    ) -> bool {
        if self.modifiers == modifiers && self.modifier_details == details {
            return false;
        }
        self.modifiers = modifiers;
        self.modifier_details = details;
        self.active && !app.tools.paused() && app.surface_modifiers(modifiers, details)
    }

    fn finish_event(
        &mut self,
        app: &mut App<impl AppBackend>,
        host: &dyn Host,
        mut outcome: EventOutcome,
    ) -> Result<EventOutcome> {
        outcome.changed |= self.settle(app, host)?;
        self.sync_cursor(app, host);
        Ok(outcome)
    }

    pub fn window_focus(
        &mut self,
        app: &mut App<impl AppBackend>,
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
                playback.modifier_details = ModifierDetails::default();
                self.pointer.wheel = None;
                self.owners.clear();
            }
            return Ok(true);
        }
        self.restore_playback(app, host)?;
        self.set_window_focus(app, active, host.scale_factor())
    }

    pub fn set_window_focus(
        &mut self,
        app: &mut App<impl AppBackend>,
        active: bool,
        scale: f64,
    ) -> Result<bool> {
        if active == self.active {
            return Ok(false);
        }
        self.active = active;
        if !active {
            self.cancel_pointer(app, scale)?;
            self.update_hover(app, None, scale)?;
            self.modifiers = Modifiers::default();
            self.modifier_details = ModifierDetails::default();
            self.owners.clear();
        }
        app.event("focus", if active { "true" } else { "false" })?;
        Ok(true)
    }

    fn resize(
        &mut self,
        app: &mut App<impl AppBackend>,
        host: &dyn Host,
        size: (u32, u32),
    ) -> Result<()> {
        let size = logical_size(size, host.scale_factor());
        if self.size != Some(size) {
            self.size = Some(size);
            app.event("resize", &format!("{},{}", size.0, size.1))?;
        }
        Ok(())
    }

    fn theme(&mut self, app: &mut App<impl AppBackend>, dark: bool) -> Result<bool> {
        app.window_theme = Some(dark);
        app.apply_theme(dark)
    }

    pub fn prepare_frame(&mut self, app: &mut App<impl AppBackend>, host: &dyn Host) -> Result<()> {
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
        // A surface can change both cursor and text state during prepare without input.
        app.prepare_surfaces(crate::Instant::now());
        self.sync_cursor(app, host);
        self.sync_ime(app, host);
        Ok(())
    }

    pub fn post_layout(&mut self, app: &mut App<impl AppBackend>) -> bool {
        if std::mem::take(&mut self.reveal)
            && let Some(id) = app.focused
        {
            app.painter.reveal(id);
        }
        app.apply_scrolls()
    }

    pub fn settle(&mut self, app: &mut App<impl AppBackend>, host: &dyn Host) -> Result<bool> {
        if app.tools.paused() {
            self.playback_input();
            return Ok(false);
        }
        self.restore_playback(app, host)?;
        let changed = self.settle_focus(app, Some(host))?;
        if app
            .focused
            .and_then(|id| app.scene.node(id))
            .is_some_and(|n| n.input.is_some() || n.kind == Kind::Surface)
        {
            prepare(app, host, self.active);
            app.reconcile_surfaces(self.active);
            self.sync_surface_capture(app);
        }
        self.sync_ime(app, host);
        Ok(changed)
    }

    pub fn settle_focus(
        &mut self,
        app: &mut App<impl AppBackend>,
        host: Option<&dyn Host>,
    ) -> Result<bool> {
        let previous = self.announced_focus;
        let mut visited = Vec::new();
        let mut outside_sent = false;
        // A passing press may have already closed the top layer. Its default
        // focus change must not dismiss the newly exposed parent too.
        let outside_press = self.outside_press.take();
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
            if !outside_sent
                && self.active
                && let Some(old) = self.announced_focus
                && let Some(layer) = app.scene.top_layer(&app.painter)
                && outside_press.is_none_or(|root| root == app.scene.nodes[layer.root].id)
                && app.scene.layer_contains(layer, old)
                && !next.is_some_and(|id| app.scene.layer_contains(layer, id))
            {
                outside_sent = true;
                let root = app.scene.nodes[layer.root].id;
                let destination = next
                    .and_then(|id| app.scene.node(id))
                    .map(|node| node.attrs.id.clone())
                    .unwrap_or_default();
                if app.dispatch(root, "focus_outside", &destination)?
                    && focus::can_focus(&app.scene, &app.painter, old)
                {
                    self.request_focus(app, Some(old));
                }
                continue;
            }
            if let Some(old) = self.announced_focus.take() {
                if self.text_selection.is_some_and(|range| {
                    next != Some(range.anchor.node) && next != Some(range.focus.node)
                }) {
                    self.text_selection = None;
                    app.painter.clear_multi_selection();
                }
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
        if self.text_selection.is_some() {
            self.sync_text_selection(app);
        } else if let Some(id) = app.focused {
            self.sync_editor(app, id);
        }
        app.reconcile_surfaces(self.active);
        self.sync_surface_capture(app);
        let previous_press = app.pressed;
        self.update_pressed(app);
        Ok(cancelled || previous != self.announced_focus || previous_press != app.pressed)
    }

    pub fn headless() -> Self {
        Self {
            active: true,
            ..Self::default()
        }
    }

    pub fn settle_headless(&mut self, app: &mut App<impl AppBackend>) -> Result<()> {
        if !app.tools.paused() {
            self.settle_focus(app, None)?;
            prepare_pointer(app, None, self.active);
            if self.reveal || app.effects.has_scrolls() {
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

    pub fn focus_headless(
        &mut self,
        app: &mut App<impl AppBackend>,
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

    pub fn selection(&self, app: &App<impl AppBackend>, id: NodeId) -> Option<(usize, usize)> {
        let node = app.scene.node(id)?;
        node.supports_selection().then_some(())?;
        if crate::app::access::is_private(&app.scene, id) {
            return None;
        }
        if self.text_selection.is_some()
            && let Some((_, a, b)) = self
                .resolved_text_selection(app)
                .into_iter()
                .find(|s| s.0 == id)
        {
            return Some((a, b));
        }
        let end = node.text.len();
        Some(
            self.editors
                .get(&id)
                .filter(|e| e.text() == node.text)
                .map_or((end, end), Editor::selection),
        )
    }

    pub(crate) fn resolved_text_selection(
        &self,
        app: &App<impl AppBackend>,
    ) -> Vec<(NodeId, usize, usize)> {
        let Some(range) = self.text_selection else {
            return Vec::new();
        };
        let (Some(&a_idx), Some(&f_idx)) = (
            app.scene.index.get(&range.anchor.node),
            app.scene.index.get(&range.focus.node),
        ) else {
            return Vec::new();
        };
        let scope = app.painter.layer_scope(&app.scene, range.anchor.node);
        if app.painter.layer_scope(&app.scene, range.focus.node) != scope {
            return Vec::new();
        }
        let (start_idx, start_byte, end_idx, end_byte) =
            if a_idx < f_idx || (a_idx == f_idx && range.anchor.byte <= range.focus.byte) {
                (a_idx, range.anchor.byte, f_idx, range.focus.byte)
            } else {
                (f_idx, range.focus.byte, a_idx, range.anchor.byte)
            };
        let clamp = |text: &str, byte: usize| text.floor_char_boundary(byte.min(text.len()));
        let mut ranges = Vec::new();
        for idx in start_idx..=end_idx {
            let node = &app.scene.nodes[idx];
            if !node.selectable()
                || app.scene.blocked(node.id)
                || crate::app::access::is_private(&app.scene, node.id)
                || app.painter.layer_scope(&app.scene, node.id) != scope
            {
                continue;
            }
            let a = if idx == start_idx {
                clamp(&node.text, start_byte)
            } else {
                0
            };
            let b = if idx == end_idx {
                clamp(&node.text, end_byte)
            } else {
                node.text.len()
            };
            if a < b {
                ranges.push((node.id, a, b));
            }
        }
        ranges
    }

    pub(crate) fn sync_text_selection(&mut self, app: &mut App<impl AppBackend>) {
        if self.text_selection.is_none() {
            app.painter.clear_multi_selection();
            return;
        }
        let ranges = self.resolved_text_selection(app);
        if ranges.is_empty() {
            self.text_selection = None;
            app.painter.clear_multi_selection();
        } else {
            app.painter.set_multi_selection(ranges);
        }
    }

    pub fn selected_text<'a>(&self, app: &'a App<impl AppBackend>) -> Option<Cow<'a, str>> {
        let id = app.focused?;
        if !self.active || app.scene.blocked(id) {
            return None;
        }
        if self.text_selection.is_some() {
            let ranges = self.resolved_text_selection(app);
            if !ranges.is_empty() {
                let mut out = String::new();
                let mut prev_parent: Option<usize> = None;
                for (nid, a, b) in ranges {
                    let Some(node) = app.scene.node(nid) else {
                        continue;
                    };
                    if !out.is_empty() {
                        let inline = prev_parent.is_some()
                            && prev_parent == node.parent
                            && node
                                .parent
                                .is_some_and(|p| app.scene.nodes[p].kind == Kind::Row);
                        if !inline {
                            out.push('\n');
                        }
                    }
                    out.push_str(&node.text[a..b]);
                    prev_parent = node.parent;
                }
                return (!out.is_empty()).then_some(Cow::Owned(out));
            }
        }
        let (a, b) = self.selection(app, id)?;
        let node = app.scene.node(id)?;
        (a != b).then(|| Cow::Borrowed(&node.text[a.min(b)..a.max(b)]))
    }

    pub fn fill(&mut self, app: &mut App<impl AppBackend>, id: NodeId, value: &str) -> Result<()> {
        if !app.scene.node(id).is_some_and(|node| node.input.is_some()) {
            bail!("stale input target");
        }
        self.edit(app, id, |editor, mode| editor.fill(value, mode))?;
        Ok(())
    }

    fn request_focus(&mut self, app: &mut App<impl AppBackend>, target: Option<NodeId>) {
        self.focus.request(&app.scene, &app.painter, target);
        app.focused = self.focus.current;
    }

    pub fn access_focus(
        &mut self,
        app: &mut App<impl AppBackend>,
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

    pub fn access_blur(
        &mut self,
        app: &mut App<impl AppBackend>,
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

    pub fn access_selection(
        &mut self,
        app: &mut App<impl AppBackend>,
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

    pub fn access_set_value(
        &mut self,
        app: &mut App<impl AppBackend>,
        id: NodeId,
        value: &str,
    ) -> Result<bool> {
        self.access_edit(app, id, value, true)
    }

    pub fn access_replace(
        &mut self,
        app: &mut App<impl AppBackend>,
        id: NodeId,
        value: &str,
    ) -> Result<bool> {
        self.access_edit(app, id, value, false)
    }

    fn access_edit(
        &mut self,
        app: &mut App<impl AppBackend>,
        id: NodeId,
        value: &str,
        all: bool,
    ) -> Result<bool> {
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
    has_handler_for(scene, id, name, None)
}

fn has_handler_for(scene: &Scene, id: NodeId, name: &str, data: Option<&str>) -> bool {
    focus::ancestors(scene, id).any(|node| {
        node.attrs
            .handlers
            .iter()
            .any(|handler| handler.matches(name, data))
    })
}

fn logical_size(size: (u32, u32), scale: f64) -> (u32, u32) {
    (
        (f64::from(size.0) / scale).round() as u32,
        (f64::from(size.1) / scale).round() as u32,
    )
}

pub fn activate(app: &mut App<impl AppBackend>, id: NodeId, name: &str, data: &str) -> Result<()> {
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

pub fn prepare(app: &mut App<impl AppBackend>, host: &dyn Host, active: bool) {
    prepare_pointer(app, Some(host), active);
}

pub fn prepare_pointer(app: &mut App<impl AppBackend>, host: Option<&dyn Host>, active: bool) {
    let (size, scale) = host.map_or((app.size, 1.0), |host| {
        let viewport = host.viewport();
        (viewport.size, viewport.scale)
    });
    app.painter.set_hover(app.hovered);
    app.painter.set_focus(app.focused.filter(|_| active));
    app.painter.prepare(&app.scene, size, scale);
}
