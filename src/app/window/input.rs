use std::{collections::HashMap, time::Instant};

use anyhow::{Result, bail, ensure};
use kurbo::Rect;
use winit::cursor::CursorIcon;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{
    ButtonSource, ElementState, FingerId, Ime, KeyEvent, MouseButton, MouseScrollDelta,
    PointerKind, PointerSource, TouchPhase, WindowEvent,
};
use winit::keyboard::{Key, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{
    ImeCapabilities, ImeEnableRequest, ImeHint, ImePurpose, ImeRequest, ImeRequestData,
    ImeSurroundingText, Theme, Window,
};

use super::super::paint::ScrollbarHit;
use super::super::{App, Kind, NodeId, Scene};
use super::editor::{Edit, Editor, Mode, Move};
use super::focus::{self, Focus};
use super::pointer::{Drag, Pointer, Position, Press};

#[derive(Default)]
pub(in crate::app) struct Input {
    pub(super) active: bool,
    pointer: Pointer,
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
    clipboard: Option<arboard::Clipboard>,
    size: Option<(u32, u32)>,
    playback: Option<PlaybackInput>,
    silent_hover: bool,
}

#[derive(Clone, Copy)]
struct ScrollbarDrag {
    hit: ScrollbarHit,
    finger: Option<FingerId>,
}

#[derive(Default)]
struct PlaybackInput {
    position: Option<Position>,
    active: bool,
    modifiers: ModifiersState,
    lost_focus: bool,
    buttons_changed: bool,
    released: Vec<(MouseButton, Option<FingerId>)>,
    ime_changed: bool,
    resized: bool,
    theme: Option<Theme>,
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
        self.pointer.reset_click();
        self.pointer.hover = None;
        self.pointer.hit = None;
        self.editors.clear();
        self.announced_focus = None;
        self.silent_hover = matches!(reason, crate::app::Remount::Preserve);
        if self.silent_hover {
            app.focused = self.focus.reconcile(&app.scene, app.focused);
            self.announced_focus = app.focused.filter(|_| self.active);
            self.reveal = app.focused.is_some();
            if let Some(theme) = window.theme() {
                app.painter.set_system_dark(theme == Theme::Dark);
            }
        } else {
            self.focus = Focus::default();
        }
    }

    pub(super) fn open(&mut self, app: &mut App, window: &dyn Window) -> Result<()> {
        self.size = None;
        self.active = window.has_focus();
        if let Some(theme) = window.theme() {
            self.theme(app, theme)?;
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
        self.restore_playback(app, window);
        let changed = match event {
            WindowEvent::SurfaceResized(size) => {
                self.resize(app, window, size)?;
                true
            }
            WindowEvent::ScaleFactorChanged { .. } => true,
            WindowEvent::ThemeChanged(theme) => {
                self.theme(app, theme)?;
                true
            }
            WindowEvent::Focused(active) => self.window_focus(app, window, active)?,
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                false
            }
            WindowEvent::PointerEntered {
                primary: true,
                position,
                ..
            } => {
                prepare(app, window, self.active);
                self.update_hover(app, Some(position), window.scale_factor())?
            }
            WindowEvent::PointerMoved {
                primary: true,
                position,
                source,
                ..
            } => {
                prepare(app, window, self.active);
                let finger = match source {
                    PointerSource::Touch { finger_id, .. } => Some(finger_id),
                    _ => None,
                };
                let changed = self.pointer_move(app, position, window.scale_factor(), finger)?;
                // No handlers ran and no button capture needs reconciliation. In
                // particular, don't sync the focused editor on every mouse sample.
                if !changed && self.pointer.pressed.is_empty() && self.scrollbar_drag.is_none() {
                    self.sync_cursor(app, window);
                    return Ok(false);
                }
                changed
            }
            WindowEvent::PointerLeft {
                primary: true,
                position,
                kind,
                ..
            } => {
                let scale = window.scale_factor();
                let mut changed = self.update_hover(app, None, scale)?;
                if let PointerKind::Touch(finger) = kind {
                    // Normal touch release is sent before PointerLeft. If the
                    // capture remains, the backend cancelled this finger.
                    if self
                        .scrollbar_drag
                        .is_some_and(|d| d.finger == Some(finger))
                    {
                        self.clear_scrollbar(app);
                        changed = true;
                    }
                    if let Some(mut press) = self.pointer.release(MouseButton::Left, Some(finger)) {
                        press.point = position.unwrap_or(press.point);
                        cancel_press(app, press, scale)?;
                        self.pointer.reset_click();
                        changed = true;
                    }
                } else {
                    // Mouse leaving does not end its native button grab.
                    for press in self
                        .pointer
                        .pressed
                        .iter_mut()
                        .filter(|press| press.finger.is_none())
                    {
                        press.point = position.unwrap_or(press.point);
                        changed |= set_drop_target(app, press, None, scale)?;
                    }
                }
                changed
            }
            WindowEvent::PointerButton {
                primary: true,
                button,
                position,
                state,
                ..
            } => {
                let Some((button, finger)) = pointer_button_id(button) else {
                    return Ok(false);
                };
                if state == ElementState::Pressed {
                    app.painter.set_focus_visible(false);
                }
                prepare(app, window, self.active);
                self.pointer_button(app, Some(window), button, position, state, finger)?
            }
            WindowEvent::MouseWheel { delta, .. } => {
                prepare(app, window, self.active);
                self.wheel(app, delta, window.scale_factor())?
            }
            WindowEvent::PinchGesture {
                delta,
                phase: TouchPhase::Started | TouchPhase::Moved,
                ..
            } if delta.is_finite() && delta != 0.0 => {
                prepare(app, window, self.active);
                let id = self
                    .pointer
                    .position
                    .and_then(|position| Self::pointer_target(app, position))
                    .or(app.focused);
                if let Some(id) = id
                    && has_handler(&app.scene, id, "zoom")
                {
                    let step = (delta * 100.0).round().clamp(-375.0, 375.0) as i64;
                    let step = if delta > 0.0 {
                        step.max(1)
                    } else {
                        step.min(-1)
                    };
                    app.dispatch(id, "zoom", &step.to_string())?;
                    true
                } else {
                    false
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } => self.key(app, window, &event)?,
            WindowEvent::Ime(event) => self.ime_event(app, event)?,
            _ => return Ok(false),
        };
        let changed = self.settle(app, window)? || changed;
        self.sync_cursor(app, window);
        Ok(changed)
    }

    fn sync_cursor(&mut self, app: &App, window: &dyn Window) {
        let icon = if self.scrollbar_hover.is_some() || self.scrollbar_drag.is_some() {
            CursorIcon::Default
        } else {
            self.pointer.cursor(&app.scene)
        };
        if icon != self.cursor {
            window.set_cursor(icon.into());
            self.cursor = icon;
        }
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
                self.intercepted.clear();
            }
            return Ok(true);
        }
        self.restore_playback(app, window);
        if active == self.active {
            return Ok(false);
        }
        self.active = active;
        if !active {
            self.cancel_pointer(app, window.scale_factor())?;
            self.update_hover(app, None, window.scale_factor())?;
            self.modifiers = ModifiersState::empty();
            self.intercepted.clear();
        }
        app.event("focus", if active { "true" } else { "false" })?;
        Ok(true)
    }

    fn playback_input(&mut self) -> &mut PlaybackInput {
        self.playback.get_or_insert_with(|| PlaybackInput {
            position: self.pointer.position,
            active: self.active,
            modifiers: self.modifiers,
            ..PlaybackInput::default()
        })
    }

    fn playback_event(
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
                let changed = self.key(app, window, &event)?;
                if !app.tools.paused() {
                    self.restore_playback(app, window);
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

    fn restore_playback(&mut self, app: &mut App, window: &dyn Window) {
        let Some(playback) = self.playback.take() else {
            return;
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
            app.painter.set_system_dark(theme == Theme::Dark);
        }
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

    fn theme(&mut self, app: &mut App, theme: Theme) -> Result<()> {
        let dark = theme == Theme::Dark;
        app.painter.set_system_dark(dark);
        app.event("theme", if dark { "dark" } else { "light" })
    }

    pub(super) fn prepare_frame(&mut self, app: &mut App, window: &dyn Window) -> Result<()> {
        if app.tools.paused() {
            self.playback_input();
            prepare(app, window, self.active);
            return Ok(());
        }
        self.restore_playback(app, window);
        self.resize(app, window, window.surface_size())?;
        prepare(app, window, self.active);
        self.reveal_focus(app);
        if self.silent_hover {
            self.hit_hover(app, self.pointer.position);
        } else {
            self.update_hover(app, self.pointer.position, window.scale_factor())?;
        }
        self.settle(app, window)?;
        prepare(app, window, self.active);
        self.reveal_focus(app);
        self.sync_cursor(app, window);
        self.sync_ime(app, window);
        Ok(())
    }

    fn reveal_focus(&mut self, app: &mut App) {
        if std::mem::take(&mut self.reveal)
            && let Some(id) = app.focused
        {
            app.painter.reveal(id);
        }
    }

    pub(super) fn settle(&mut self, app: &mut App, window: &dyn Window) -> Result<bool> {
        if app.tools.paused() {
            self.playback_input();
            return Ok(false);
        }
        self.restore_playback(app, window);
        let cancelled = self.reconcile_pointer(app, window.scale_factor())?;

        let previous = self.announced_focus;
        let mut visited = Vec::new();
        loop {
            let next = self.focus.reconcile(&app.scene, app.focused);
            app.focused = next;
            let next = next.filter(|_| self.active);
            if next == self.announced_focus {
                break;
            }
            if let Some(old) = self.announced_focus.take() {
                if let Some(editor) = self.editors.get_mut(&old) {
                    editor.end_group();
                }
                self.ime.reset(app, window);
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
        self.editors
            .retain(|&id, _| app.scene.node(id).is_some_and(|node| node.input.is_some()));
        if let Some(id) = app.focused {
            self.sync_editor(app, id);
        }
        let previous_press = app.pressed;
        self.update_pressed(app);
        self.sync_ime(app, window);
        Ok(cancelled || previous != self.announced_focus || previous_press != app.pressed)
    }

    fn sync_ime(&mut self, app: &mut App, window: &dyn Window) {
        let field = app.focused.filter(|_| self.active).and_then(|id| {
            let node = app.scene.node(id)?;
            let editor = self.editors.get(&id)?;
            Some((id, Mode::from(node.attrs.mode.as_str()), editor))
        });
        self.ime.sync(app, window, field);
    }

    fn request_focus(&mut self, app: &mut App, target: Option<NodeId>) {
        self.focus.set(&app.scene, target);
        app.focused = self.focus.current;
    }

    pub(in crate::app) fn access_focus(
        &mut self,
        app: &mut App,
        id: NodeId,
        window: &dyn Window,
    ) -> Result<bool> {
        if app.tools.paused() || !focus::can_focus(&app.scene, id) {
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
        self.edit(app, id, |editor, mode| {
            if mode == Mode::Password {
                return false;
            }
            if all {
                editor.select_all();
            }
            if value.is_empty() {
                editor.cut_selection(mode)
            } else {
                editor.insert(value, mode, Edit::Separate)
            }
        })
    }

    fn raw_target(app: &App, position: Position) -> Option<NodeId> {
        app.painter
            .hit_node(position.x, position.y)
            .filter(|&id| !app.scene.blocked(id))
    }

    fn pointer_target(app: &App, position: Position) -> Option<NodeId> {
        Self::raw_target(app, position).map(|id| Self::event_target(&app.scene, id))
    }

    fn event_target(scene: &Scene, id: NodeId) -> NodeId {
        // A label or decoration within a control moves with the control's hit area.
        // Use the control's own origin, not the origin of that incidental child.
        focus::ancestors(scene, id)
            .find(|node| {
                node.click.is_some() || node.input.is_some() || !node.attrs.handlers.is_empty()
            })
            .map_or(id, |node| node.id)
    }

    fn clear_scrollbar(&mut self, app: &mut App) {
        self.scrollbar_drag = None;
        self.scrollbar_hover = None;
        app.painter.scrollbar_highlight = None;
    }

    fn hit_hover(&mut self, app: &mut App, position: Option<Position>) {
        self.pointer.position = position;
        let bar = self.scrollbar_drag.map(|d| d.hit).or_else(|| {
            let point = position?;
            app.painter.hit_scrollbar(&app.scene, point.x, point.y)
        });
        self.scrollbar_hover = bar.map(|hit| (hit.node, hit.vertical));
        app.painter.scrollbar_highlight = self.scrollbar_hover;
        self.pointer.hit = position
            .filter(|_| bar.is_none())
            .and_then(|point| Self::raw_target(app, point));
        self.pointer.hover = self
            .pointer
            .hit
            .map(|id| Self::event_target(&app.scene, id));
        app.hovered = self.pointer.hover;
    }

    fn update_hover(
        &mut self,
        app: &mut App,
        position: Option<Position>,
        scale: f64,
    ) -> Result<bool> {
        self.silent_hover = false;
        let last = self.pointer.position;
        let old = self.pointer.hover;
        let previous_bar = self.scrollbar_hover;
        self.hit_hover(app, position);
        let next = self.pointer.hover;
        let bar_changed = previous_bar != self.scrollbar_hover;
        if next == old {
            return Ok(bar_changed);
        }
        let mut changed = bar_changed
            || app.tools.inspecting_hover()
            || app.painter.scrollbar_owner(old) != app.painter.scrollbar_owner(next)
            || old.is_some_and(|id| app.painter.hover_affects_paint(id))
            || next.is_some_and(|id| app.painter.hover_affects_paint(id));
        if let Some(id) = old
            && let Some(point) = position.or(last)
            && has_handler(&app.scene, id, "pointer_leave")
        {
            app.dispatch(id, "pointer_leave", &pointer_data(app, id, point, scale))?;
            changed = true;
        }
        // The leave handler may have changed the receiving subtree.
        if let Some((id, point)) = next.zip(position)
            && has_handler(&app.scene, id, "pointer_enter")
        {
            app.dispatch(id, "pointer_enter", &pointer_data(app, id, point, scale))?;
            changed = true;
        }
        Ok(changed)
    }

    fn pointer_move(
        &mut self,
        app: &mut App,
        position: Position,
        scale: f64,
        finger: Option<FingerId>,
    ) -> Result<bool> {
        if let Some(drag) = self.scrollbar_drag {
            if drag.finger == finger {
                self.pointer.position = Some(position);
                self.reveal = false;
                app.painter.drag_scrollbar(drag.hit, position.x, position.y);
            }
            return Ok(true);
        }
        let mut changed = self.update_hover(app, Some(position), scale)?;
        if self.pointer.pressed.is_empty() {
            if let Some(id) = self.pointer.hover
                && has_handler(&app.scene, id, "pointer_move")
            {
                app.dispatch(id, "pointer_move", &pointer_data(app, id, position, scale))?;
                changed = true;
            }
            return Ok(changed);
        }
        let mut last_target = None;
        let mut prevented = false;
        for press in self
            .pointer
            .pressed
            .iter_mut()
            .filter(|press| press.finger == finger)
        {
            press.point = position;
            if press_blocked(app, press) {
                continue;
            }
            if last_target != Some(press.target) {
                changed |= focus::ancestors(&app.scene, press.target).any(|node| {
                    node.input.is_some()
                        || node.attrs.drag_source
                        || node.attrs.handlers.iter().any(|handler| {
                            matches!(
                                handler.name.as_str(),
                                "pointer_move" | "drag" | "drag_start"
                            )
                        })
                });
                prevented = dispatch_pointer(app, press.target, "pointer_move", position, scale)?;
                last_target = Some(press.target);
            }
            if prevented || press_blocked(app, press) {
                continue;
            }
            if update_drag(app, press, scale)?
                && press.default
                && app.focused == Some(press.target)
                && let Some(byte) = app
                    .painter
                    .text_position(press.target, position.x, position.y)
                && let Some((editor, _)) = editor(&mut self.editors, app, press.target)
            {
                editor.place(byte, true);
                let (anchor, caret) = editor.selection();
                app.painter.set_selection(press.target, anchor, caret);
            }
        }
        Ok(changed)
    }

    fn pointer_button(
        &mut self,
        app: &mut App,
        window: Option<&dyn Window>,
        button: MouseButton,
        position: Position,
        state: ElementState,
        finger: Option<FingerId>,
    ) -> Result<bool> {
        let scale = window.map_or(1.0, |window| window.scale_factor());
        let physical_button = button;
        let button = if cfg!(target_os = "macos")
            && finger.is_none()
            && button == MouseButton::Left
            && self.modifiers.control_key()
        {
            MouseButton::Right
        } else {
            button
        };
        if physical_button == MouseButton::Left
            && state == ElementState::Released
            && self.scrollbar_drag.is_some_and(|d| d.finger == finger)
        {
            self.scrollbar_drag = None;
            self.update_hover(app, Some(position), scale)?;
            return Ok(true);
        }
        if button == MouseButton::Left
            && state == ElementState::Pressed
            && let Some(hit) = app
                .painter
                .hit_scrollbar(&app.scene, position.x, position.y)
        {
            self.pointer.reset_click();
            self.scrollbar_drag = Some(ScrollbarDrag { hit, finger });
            self.reveal = false;
            if !hit.on_thumb {
                app.painter.drag_scrollbar(hit, position.x, position.y);
            }
            self.update_hover(app, Some(position), scale)?;
            return Ok(true);
        }
        let mut changed = self.update_hover(app, Some(position), scale)?;
        let previous = (app.pressed, app.focused);
        let hit = self.pointer.hover;
        if state == ElementState::Pressed {
            if button != MouseButton::Left {
                self.pointer.reset_click();
            }
            if let Some(target) = hit {
                changed |= has_handler(&app.scene, target, "pointer_down")
                    || app
                        .scene
                        .node(target)
                        .is_some_and(|node| node.input.is_some());
                let drag_target = focus::ancestors(&app.scene, target)
                    .find(|node| {
                        node.attrs.handlers.iter().any(|handler| {
                            matches!(
                                handler.name.as_str(),
                                "drag_start" | "drag" | "drag_end" | "drag_cancel"
                            )
                        })
                    })
                    .map_or(target, |node| node.id);
                let mut press = Press::new(
                    physical_button,
                    finger,
                    target,
                    drag_target,
                    position,
                    local(app, drag_target, position, scale),
                );
                press.button = button;
                press.default = !dispatch_pointer(app, target, "pointer_down", position, scale)?;
                if !press.default {
                    press.drag = Drag::Prevented;
                }
                if !press_blocked(app, &press) {
                    if press.default && button == MouseButton::Left {
                        if let Some(id) = focus::pointer_focus(&app.scene, target) {
                            if let Some(window) = window
                                && self.ime.field == Some(id)
                                && app.painter.is_composing()
                            {
                                self.ime.reset(app, window);
                            }
                            self.request_focus(app, Some(id));
                            prepare_pointer(app, window, self.active);
                            if let Some(byte) =
                                app.painter.text_position(id, position.x, position.y)
                            {
                                let extend = self.modifiers.shift_key();
                                self.edit(app, id, |editor, _| {
                                    editor.place(byte, extend);
                                    false
                                })?;
                            }
                        } else if !focus::ancestors(&app.scene, target).any(|node| {
                            (node.attrs.tab_index < 0 && node.attrs.tab_index != i32::MIN)
                                || node.attrs.modal
                        }) {
                            self.request_focus(app, None);
                        }
                    }
                    self.pointer.press(press);
                }
            } else if button == MouseButton::Left
                && app.scene.modal.is_none()
                && app.painter.hit_node(position.x, position.y).is_none()
            {
                self.request_focus(app, None);
                self.pointer.reset_click();
            }
        } else if let Some(mut press) = self.pointer.release(physical_button, finger) {
            let button = press.button;
            changed |= focus::ancestors(&app.scene, press.target).any(|node| {
                node.click.is_some() || node.input.is_some() || !node.attrs.handlers.is_empty()
            });
            let moved_since_event = press.point != position;
            press.point = position;
            if !press_blocked(app, &press) {
                if moved_since_event {
                    update_drag(app, &mut press, scale)?;
                }
                let prevented = dispatch_pointer(app, press.target, "pointer_up", position, scale)?;
                if prevented || press_blocked(app, &press) {
                    finish_drag(app, &mut press, scale, true)?;
                } else if press.drag == Drag::Started {
                    prepare_pointer(app, window, self.active);
                    finish_drag(app, &mut press, scale, false)?;
                }
                if press.default
                    && press.drag == Drag::Pending
                    && !press.moved(position, scale)
                    && !prevented
                    && hit == Some(press.target)
                    && !app.scene.blocked(press.target)
                {
                    match button {
                        MouseButton::Left => {
                            let id = press.target;
                            let double =
                                self.pointer
                                    .double_click(id, position, scale, Instant::now());
                            let data = pointer_data(app, id, position, scale);
                            activate(app, id, "click", &data)?;
                            if double
                                && !app.scene.blocked(id)
                                && !app.dispatch(id, "double_click", &data)?
                            {
                                prepare_pointer(app, window, self.active);
                                if let Some(byte) =
                                    app.painter.text_position(id, position.x, position.y)
                                {
                                    self.edit(app, id, |editor, _| {
                                        editor.select_word(byte);
                                        false
                                    })?;
                                }
                            }
                        }
                        MouseButton::Right => {
                            context_menu(app, press.target, position, scale)?;
                        }
                        _ => {
                            dispatch_pointer(app, press.target, "aux_click", position, scale)?;
                        }
                    }
                } else if button == MouseButton::Left {
                    self.pointer.reset_click();
                }
            } else {
                cancel_press(app, press, scale)?;
            }
        }
        self.update_pressed(app);
        Ok(changed || previous != (app.pressed, app.focused))
    }

    fn reconcile_pointer(&mut self, app: &mut App, scale: f64) -> Result<bool> {
        let mut changed = false;
        if self
            .scrollbar_drag
            .is_some_and(|d| app.scene.blocked(d.hit.node))
        {
            self.clear_scrollbar(app);
            changed = true;
        }
        let mut index = 0;
        while index < self.pointer.pressed.len() {
            let press = &mut self.pointer.pressed[index];
            if press_blocked(app, press) {
                let press = self.pointer.pressed.remove(index);
                cancel_press(app, press, scale)?;
                self.pointer.reset_click();
                changed = true;
            } else {
                if press.drop_target.is_some_and(|id| app.scene.blocked(id)) {
                    changed |= set_drop_target(app, press, None, scale)?;
                }
                index += 1;
            }
        }
        Ok(changed)
    }

    fn cancel_pointer(&mut self, app: &mut App, scale: f64) -> Result<()> {
        self.clear_scrollbar(app);
        let mut pressed = std::mem::take(&mut self.pointer.pressed);
        self.pointer.reset_click();
        self.update_pressed(app);
        for press in pressed.drain(..) {
            cancel_press(app, press, scale)?;
        }
        self.pointer.pressed = pressed;
        Ok(())
    }

    fn update_pressed(&self, app: &mut App) {
        let press = self
            .pointer
            .pressed
            .iter()
            .find(|press| press.button == MouseButton::Left && press.default);
        // Capture drives gestures and dispatch even when there is no pressed style.
        let target = press.and_then(|press| {
            if press.drag == Drag::Started && has_handler(&app.scene, press.drag_target, "drag") {
                Some(press.drag_target)
            } else {
                app.hovered.filter(|&id| id == press.target)
            }
        });
        app.pressed = app.painter.set_pressed(&app.scene, target);
    }

    fn wheel(&mut self, app: &mut App, delta: MouseScrollDelta, scale: f64) -> Result<bool> {
        let Some(point) = self.pointer.position else {
            return Ok(false);
        };
        let (dx, dy) = match delta {
            MouseScrollDelta::LineDelta(x, y) => {
                (f64::from(x) * 40.0 * scale, f64::from(y) * 40.0 * scale)
            }
            MouseScrollDelta::PixelDelta(point) => (point.x, point.y),
            _ => return Ok(false),
        };
        let Some(id) = Self::pointer_target(app, point) else {
            return Ok(false);
        };
        let handler = has_handler(&app.scene, id, "wheel");
        if handler
            && app.dispatch(
                id,
                "wheel",
                &format!("{},{}", logical(-dx, scale), logical(-dy, scale)),
            )?
        {
            return Ok(true);
        }
        let moved = app.painter.scroll_xy_at(point.x, point.y, -dx, -dy);
        if moved {
            self.reveal = false;
            self.update_hover(app, Some(point), scale)?;
        }
        Ok(handler || moved)
    }

    fn key(&mut self, app: &mut App, window: &dyn Window, event: &KeyEvent) -> Result<bool> {
        let (active, modifiers) = self
            .playback
            .as_ref()
            .map_or((self.active, self.modifiers), |playback| {
                (playback.active, playback.modifiers)
            });
        if !active {
            return Ok(false);
        }
        let pressed = event.state == ElementState::Pressed;
        if let Some(index) = self
            .intercepted
            .iter()
            .position(|key| *key == event.physical_key)
        {
            if !pressed {
                self.intercepted.swap_remove(index);
            }
            return Ok(false);
        }
        let paused = app.tools.paused();
        if !pressed {
            if !paused
                && let Some(id) = app.focused.or_else(|| key_target(&app.scene))
                && has_handler(&app.scene, id, "key_up")
            {
                let chord = chord(event.key_without_modifiers.as_ref(), modifiers);
                app.dispatch(id, "key_up", &chord)?;
                return Ok(true);
            }
            return Ok(false);
        }
        let chord = chord(event.key_without_modifiers.as_ref(), modifiers);
        if !event.repeat {
            if chord == "Escape"
                && !paused
                && (self.scrollbar_drag.is_some() || !self.pointer.pressed.is_empty())
            {
                self.intercepted.push(event.physical_key);
                self.cancel_pointer(app, window.scale_factor())?;
                return Ok(true);
            }
            if matches!(
                chord.as_str(),
                "F12" | "F11" | "F10" | "F9" | "F8" | "F7" | "F6" | "Escape"
            ) && app.debug_key(&chord)?
            {
                self.intercepted.push(event.physical_key);
                return Ok(true);
            }
        }
        if paused {
            self.intercepted.push(event.physical_key);
            return Ok(false);
        }
        app.painter.set_focus_visible(true);
        if let Some(id) = app.focused.or_else(|| key_target(&app.scene))
            && (app.dispatch(id, "key_down", &chord)?
                || (event.repeat && app.dispatch(id, "key_repeat", &chord)?))
        {
            return Ok(true);
        }
        if !app.painter.is_composing() {
            app.event("key", &chord)?;
            self.default_key(app, window, event)?;
        }
        Ok(true)
    }

    fn default_key(&mut self, app: &mut App, window: &dyn Window, event: &KeyEvent) -> Result<()> {
        let key = event.logical_key.as_ref();
        if key == Key::Named(NamedKey::Tab)
            && !self.modifiers.control_key()
            && !self.modifiers.alt_key()
            && !self.modifiers.meta_key()
        {
            let next = focus::tab(&app.scene, app.focused, self.modifiers.shift_key());
            self.request_focus(app, next);
            return Ok(());
        }
        let focused = app.focused.filter(|&id| !app.scene.blocked(id));
        let Some(id) = focused
            .or_else(|| key_target(&app.scene))
            .filter(|&id| !app.scene.blocked(id))
        else {
            return Ok(());
        };
        let node = app.scene.node(id).unwrap();
        let is_input = focused.is_some() && node.input.is_some();
        if !event.repeat
            && (key == Key::Named(NamedKey::ContextMenu)
                || (key == Key::Named(NamedKey::F10) && self.modifiers.shift_key()))
        {
            prepare(app, window, self.active);
            let (x, y) = app.painter.center(id);
            context_menu(app, id, Position::new(x, y), window.scale_factor())?;
            return Ok(());
        }
        if is_input {
            if key == Key::Named(NamedKey::Enter)
                && Mode::from(node.attrs.mode.as_str()) != Mode::Multiline
            {
                if !event.repeat {
                    activate(app, id, "submit", "")?;
                }
            } else {
                self.editor_key(app, window, id, event)?;
            }
        } else if focused.is_some()
            && !event.repeat
            && focus::can_activate(node)
            && (key == Key::Named(NamedKey::Enter) || key == Key::Character(" "))
            && !self.modifiers.control_key()
            && !self.modifiers.alt_key()
            && !self.modifiers.meta_key()
        {
            prepare(app, window, self.active);
            let (x, y) = app.painter.center(id);
            let data = pointer_data(app, id, Position::new(x, y), window.scale_factor());
            activate(app, id, "click", &data)?;
        } else {
            let line = 40.0 * window.scale_factor();
            let page = f64::from(window.surface_size().height) * 0.9;
            let (dx, dy) = match key {
                Key::Named(NamedKey::ArrowUp) => (0.0, -line),
                Key::Named(NamedKey::ArrowDown) => (0.0, line),
                Key::Named(NamedKey::ArrowLeft) => (-line, 0.0),
                Key::Named(NamedKey::ArrowRight) => (line, 0.0),
                Key::Named(NamedKey::PageUp) => (0.0, -page),
                Key::Named(NamedKey::PageDown) => (0.0, page),
                _ => return Ok(()),
            };
            prepare(app, window, self.active);
            let Some(visible) = app.painter.visible_rect(id) else {
                return Ok(());
            };
            let center = visible.center();
            if app.painter.scroll_xy_at(center.x, center.y, dx, dy) {
                self.reveal = false;
            }
        }
        Ok(())
    }

    fn editor_key(
        &mut self,
        app: &mut App,
        window: &dyn Window,
        id: NodeId,
        event: &KeyEvent,
    ) -> Result<()> {
        let modifiers = self.modifiers;
        let extend = modifiers.shift_key();
        let alt_graph = modifiers.control_key() && modifiers.alt_key() && !modifiers.meta_key();
        let primary = if cfg!(target_os = "macos") {
            modifiers.meta_key()
        } else {
            modifiers.control_key() && !alt_graph
        };
        let word = if cfg!(target_os = "macos") {
            modifiers.alt_key()
        } else {
            primary
        };
        let key = event.logical_key.as_ref();
        if primary {
            match event.key_without_modifiers.as_ref() {
                Key::Character("a" | "A") => {
                    return self
                        .edit(app, id, |editor, _| {
                            editor.select_all();
                            false
                        })
                        .map(|_| ());
                }
                Key::Character("c" | "C" | "x" | "X") => {
                    let cut = matches!(
                        event.key_without_modifiers.as_ref(),
                        Key::Character("x" | "X")
                    );
                    let selected = editor(&mut self.editors, app, id)
                        .filter(|(editor, mode)| {
                            *mode != Mode::Password && !editor.selected_text().is_empty()
                        })
                        .map(|(editor, _)| editor.selected_text().to_owned());
                    if let Some(selected) = selected
                        && self
                            .clipboard()
                            .is_some_and(|clipboard| clipboard.set_text(selected).is_ok())
                        && cut
                    {
                        self.edit(app, id, Editor::cut_selection)?;
                    }
                    return Ok(());
                }
                Key::Character("v" | "V") => {
                    if let Some(text) = self
                        .clipboard()
                        .and_then(|clipboard| clipboard.get_text().ok())
                    {
                        self.edit(app, id, |editor, mode| {
                            editor.insert(&text, mode, Edit::Separate)
                        })?;
                    }
                    return Ok(());
                }
                Key::Character("z" | "Z" | "y" | "Y") => {
                    let redo = extend
                        || matches!(
                            event.key_without_modifiers.as_ref(),
                            Key::Character("y" | "Y")
                        );
                    self.edit(app, id, |editor, _| editor.history(redo))?;
                    return Ok(());
                }
                _ => {}
            }
        }
        let movement = match key {
            Key::Named(NamedKey::ArrowLeft) if primary && cfg!(target_os = "macos") => {
                Some(Move::Start)
            }
            Key::Named(NamedKey::ArrowRight) if primary && cfg!(target_os = "macos") => {
                Some(Move::End)
            }
            Key::Named(NamedKey::ArrowLeft) => Some(if word {
                Move::PreviousWord
            } else {
                Move::Previous
            }),
            Key::Named(NamedKey::ArrowRight) => {
                Some(if word { Move::NextWord } else { Move::Next })
            }
            Key::Named(NamedKey::ArrowUp) if primary && cfg!(target_os = "macos") => {
                Some(Move::DocumentStart)
            }
            Key::Named(NamedKey::ArrowDown) if primary && cfg!(target_os = "macos") => {
                Some(Move::DocumentEnd)
            }
            Key::Named(NamedKey::ArrowUp) => Some(Move::Line(-1)),
            Key::Named(NamedKey::ArrowDown) => Some(Move::Line(1)),
            Key::Named(NamedKey::Home) => Some(if primary {
                Move::DocumentStart
            } else {
                Move::Start
            }),
            Key::Named(NamedKey::End) => Some(if primary {
                Move::DocumentEnd
            } else {
                Move::End
            }),
            _ => None,
        };
        if let Some(movement) = movement {
            let visual = match movement {
                Move::DocumentStart | Move::DocumentEnd => None,
                _ => {
                    prepare(app, window, self.active);
                    self.editors.get(&id).and_then(|editor| {
                        let (direction, word) = match movement {
                            Move::Line(lines) => {
                                let (from, distance) = editor.vertical_target(lines);
                                return app.painter.vertical_text_position(id, from, distance);
                            }
                            Move::Previous => (-1, false),
                            Move::Next => (1, false),
                            Move::PreviousWord => (-1, true),
                            Move::NextWord => (1, true),
                            Move::Start => (-2, false),
                            Move::End => (2, false),
                            Move::DocumentStart | Move::DocumentEnd => unreachable!(),
                        };
                        let (anchor, caret) = editor.selection();
                        app.painter
                            .horizontal_text_position(id, anchor, caret, direction, word, extend)
                    })
                }
            };
            self.reveal = true;
            self.edit(app, id, |editor, _| {
                editor.move_caret(movement, extend, visual);
                false
            })?;
        } else if key == Key::Named(NamedKey::Backspace) || key == Key::Named(NamedKey::Delete) {
            self.edit(app, id, |editor, mode| {
                editor.delete(key == Key::Named(NamedKey::Backspace), word, mode)
            })?;
        } else if !primary && !modifiers.meta_key() && (!modifiers.control_key() || alt_graph) {
            if key == Key::Named(NamedKey::Enter) {
                self.edit(app, id, |editor, mode| {
                    editor.insert("\n", mode, Edit::Typing)
                })?;
            } else if let Some(text) = event.text.as_deref() {
                self.edit(app, id, |editor, mode| {
                    editor.insert(text, mode, Edit::Typing)
                })?;
            }
        }
        Ok(())
    }

    fn clipboard(&mut self) -> Option<&mut arboard::Clipboard> {
        if self.clipboard.is_none() {
            match arboard::Clipboard::new() {
                Ok(clipboard) => self.clipboard = Some(clipboard),
                Err(error) => eprintln!("Clipboard unavailable: {error}"),
            }
        }
        self.clipboard.as_mut()
    }

    fn edit(
        &mut self,
        app: &mut App,
        id: NodeId,
        update: impl FnOnce(&mut Editor, Mode) -> bool,
    ) -> Result<bool> {
        if app.tools.paused() || app.scene.blocked(id) {
            return Ok(false);
        }
        let Some((editor, mode)) = editor(&mut self.editors, app, id) else {
            return Ok(false);
        };
        let changed = update(editor, mode);
        let (anchor, caret) = editor.selection();
        app.painter.set_selection(id, anchor, caret);
        if changed {
            self.reveal = true;
            app.input(id, editor.text().to_owned())?;
            self.sync_editor(app, id);
        }
        Ok(changed)
    }

    fn sync_editor(&mut self, app: &mut App, id: NodeId) {
        if let Some((editor, _)) = editor(&mut self.editors, app, id) {
            let (anchor, caret) = editor.selection();
            app.painter.set_selection(id, anchor, caret);
        }
    }

    fn ime_event(&mut self, app: &mut App, event: Ime) -> Result<bool> {
        match event {
            Ime::Enabled => {
                self.ime.ready = self.ime.field.is_some();
                return Ok(false);
            }
            Ime::Disabled => {
                self.ime.ready = false;
                return Ok(app.painter.clear_preedit());
            }
            _ => {}
        }
        let Some(id) = self
            .ime
            .field
            .filter(|id| self.ime.ready && app.focused == Some(*id))
        else {
            return Ok(false);
        };
        match event {
            Ime::Preedit(text, cursor) => {
                if app.dispatch(id, "ime_preedit", &text)? {
                    app.painter.clear_preedit();
                } else {
                    self.sync_editor(app, id);
                    app.painter
                        .set_preedit(id, text, cursor.map(|(_, end)| end));
                    self.reveal = true;
                }
            }
            Ime::Commit(text) => {
                app.painter.clear_preedit();
                if !app.dispatch(id, "ime_commit", &text)? {
                    self.edit(app, id, |editor, mode| {
                        editor.insert(&text, mode, Edit::Separate)
                    })?;
                }
            }
            Ime::DeleteSurrounding {
                before_bytes,
                after_bytes,
            } => {
                self.edit(app, id, |editor, mode| {
                    editor.delete_surrounding(before_bytes, after_bytes, mode)
                })?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}

/// Drive the same captured path as a native drag without a window for smoke scenarios.
pub(crate) fn drag(app: &mut App, from: NodeId, to: NodeId, cancelled: bool) -> Result<()> {
    let mut input = Input {
        active: true,
        ..Input::default()
    };
    prepare_pointer(app, None, true);
    let (x, y) = app.painter.center(from);
    let start = Position::new(x, y);
    let is_over = |app: &App, id, point| {
        Input::raw_target(app, point)
            .is_some_and(|hit| focus::ancestors(&app.scene, hit).any(|node| node.id == id))
    };
    ensure!(
        is_over(app, from, start),
        "drag source is not visible and hittable"
    );
    input.pointer_button(
        app,
        None,
        MouseButton::Left,
        start,
        ElementState::Pressed,
        None,
    )?;
    prepare_pointer(app, None, true);
    let (x, y) = app.painter.center(to);
    let end = Position::new(x, y);
    ensure!(
        is_over(app, to, end),
        "drag destination is not visible and hittable"
    );
    input.pointer_move(app, end, 1.0, None)?;
    ensure!(
        input
            .pointer
            .pressed
            .iter()
            .any(|press| press.drag == Drag::Started),
        "drag did not start (source and destination must be more than 4 px apart)"
    );
    if cancelled {
        input.cancel_pointer(app, 1.0)?;
    } else {
        input.pointer_button(
            app,
            None,
            MouseButton::Left,
            end,
            ElementState::Released,
            None,
        )?;
    }
    Ok(())
}

fn editor<'a>(
    editors: &'a mut HashMap<NodeId, Editor>,
    app: &App,
    id: NodeId,
) -> Option<(&'a mut Editor, Mode)> {
    let node = app.scene.node(id)?;
    node.input.as_ref()?;
    let editor = editors.entry(id).or_insert_with(|| Editor::new(&node.text));
    editor.sync(&node.text);
    Some((editor, Mode::from(node.attrs.mode.as_str())))
}

fn has_handler(scene: &Scene, id: NodeId, name: &str) -> bool {
    focus::ancestors(scene, id).any(|node| {
        node.attrs
            .handlers
            .iter()
            .any(|handler| handler.name == name)
    })
}

fn local(app: &App, id: NodeId, point: Position, scale: f64) -> (f64, f64) {
    app.painter
        .local_position(id, point.x, point.y)
        .unwrap_or((point.x / scale, point.y / scale))
}

fn pointer_data(app: &App, id: NodeId, point: Position, scale: f64) -> String {
    let (x, y) = local(app, id, point, scale);
    format!("{x},{y}")
}

fn dispatch_pointer(
    app: &mut App,
    id: NodeId,
    name: &str,
    point: Position,
    scale: f64,
) -> Result<bool> {
    if !has_handler(&app.scene, id, name) {
        return Ok(false);
    }
    app.dispatch(id, name, &pointer_data(app, id, point, scale))
}

fn pointer_button_id(button: ButtonSource) -> Option<(MouseButton, Option<FingerId>)> {
    let finger = match &button {
        ButtonSource::Touch { finger_id, .. } => Some(*finger_id),
        _ => None,
    };
    Some((button.mouse_button()?, finger))
}

fn logical_size(size: PhysicalSize<u32>, scale: f64) -> (u32, u32) {
    let size = size.to_logical::<u32>(scale);
    (size.width, size.height)
}

fn logical(physical: f64, scale: f64) -> i64 {
    (physical / scale).round() as i64
}

fn context_menu(app: &mut App, id: NodeId, point: Position, scale: f64) -> Result<()> {
    if has_handler(&app.scene, id, "context_menu") {
        app.dispatch(
            id,
            "context_menu",
            &format!("{},{}", logical(point.x, scale), logical(point.y, scale)),
        )?;
    }
    Ok(())
}

fn press_blocked(app: &App, press: &Press) -> bool {
    app.scene.blocked(press.target)
        || (press.drag_target != press.target && app.scene.blocked(press.drag_target))
}

fn dispatch_drag(
    app: &mut App,
    id: NodeId,
    name: &str,
    press: &Press,
    scale: f64,
    drop: bool,
) -> Result<bool> {
    if !has_handler(&app.scene, id, name) {
        return Ok(false);
    }
    let (x, y) = local(app, id, press.point, scale);
    let dx = logical(press.point.x - press.start.x, scale);
    let dy = logical(press.point.y - press.start.y, scale);
    let (ox, oy) = press.origin;
    let mut data = format!(
        "{},{},{dx},{dy},{},{}",
        x.round() as i64,
        y.round() as i64,
        ox.round() as i64,
        oy.round() as i64
    );
    if drop {
        data.push(',');
        if let Some(node) = app.scene.node(press.drag_target) {
            data.push_str(&node.attrs.id);
        }
    }
    app.dispatch(id, name, &data)
}

fn drop_target(app: &App, press: &Press) -> Option<NodeId> {
    if !app.scene.node(press.drag_target)?.attrs.drag_source {
        return None;
    }
    let hit = Input::raw_target(app, press.point)?;
    let mut target = None;
    for node in focus::ancestors(&app.scene, hit) {
        if node.id == press.drag_target {
            return None;
        }
        if target.is_none()
            && node
                .attrs
                .handlers
                .iter()
                .any(|handler| handler.name == "drop")
        {
            target = Some(node.id);
        }
    }
    target.filter(|&id| !app.scene.blocked(id))
}

fn set_drop_target(
    app: &mut App,
    press: &mut Press,
    next: Option<NodeId>,
    scale: f64,
) -> Result<bool> {
    if press.drop_target == next {
        return Ok(false);
    }
    if let Some(old) = press.drop_target.take() {
        dispatch_drag(app, old, "drop_leave", press, scale, true)?;
    }
    if let Some(id) = next.filter(|&id| !app.scene.blocked(id)) {
        press.drop_target = Some(id);
        dispatch_drag(app, id, "drop_enter", press, scale, true)?;
    }
    Ok(true)
}

// True means the default text selection can follow this motion.
fn update_drag(app: &mut App, press: &mut Press, scale: f64) -> Result<bool> {
    if press.button != MouseButton::Left {
        return Ok(false);
    }
    if press.drag == Drag::Pending && press.moved(press.point, scale) {
        let prevented = dispatch_drag(app, press.drag_target, "drag_start", press, scale, false)?;
        press.drag = if prevented && !press_blocked(app, press) {
            Drag::Prevented
        } else {
            Drag::Started
        };
    }
    if press.drag != Drag::Started || press_blocked(app, press) {
        return Ok(false);
    }
    let prevented = dispatch_drag(app, press.drag_target, "drag", press, scale, false)?;
    let next = (!press_blocked(app, press))
        .then(|| drop_target(app, press))
        .flatten();
    set_drop_target(app, press, next, scale)?;
    Ok(!prevented)
}

fn finish_drag(app: &mut App, press: &mut Press, scale: f64, cancelled: bool) -> Result<()> {
    if press.drag != Drag::Started {
        return Ok(());
    }
    let next = if cancelled {
        None
    } else {
        drop_target(app, press)
    };
    set_drop_target(app, press, next, scale)?;
    let cancelled = cancelled || press_blocked(app, press);
    if cancelled {
        set_drop_target(app, press, None, scale)?;
    } else if let Some(id) = press.drop_target.take() {
        dispatch_drag(app, id, "drop", press, scale, true)?;
    }
    let event = if cancelled { "drag_cancel" } else { "drag_end" };
    dispatch_drag(app, press.drag_target, event, press, scale, false)?;
    Ok(())
}

fn cancel_press(app: &mut App, mut press: Press, scale: f64) -> Result<()> {
    dispatch_pointer(app, press.target, "pointer_cancel", press.point, scale)?;
    finish_drag(app, &mut press, scale, true)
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

fn key_target(scene: &Scene) -> Option<NodeId> {
    scene
        .modal
        .or_else(|| (!scene.nodes.is_empty()).then_some(0))
        .map(|index| scene.nodes[index].id)
}

fn chord(key: Key<&str>, modifiers: ModifiersState) -> String {
    let mut data = String::new();
    let named = if let Key::Named(named) = key {
        Some(named)
    } else {
        None
    };
    if modifiers.control_key() && named != Some(NamedKey::Control) {
        data.push_str("Ctrl+");
    }
    if modifiers.alt_key() && !matches!(named, Some(NamedKey::Alt | NamedKey::AltGraph)) {
        data.push_str("Alt+");
    }
    if modifiers.shift_key() && named != Some(NamedKey::Shift) {
        data.push_str("Shift+");
    }
    if modifiers.meta_key() && named != Some(NamedKey::Meta) {
        data.push_str("Meta+");
    }
    match key {
        Key::Character(" ") => data.push_str("Space"),
        Key::Character(value) => {
            if modifiers.intersects(ModifiersState::CONTROL | ModifiersState::META)
                && let [letter] = value.as_bytes()
                && letter.is_ascii_uppercase()
            {
                data.push(char::from(letter.to_ascii_lowercase()));
            } else {
                data.push_str(value);
            }
        }
        Key::Named(key) => {
            use std::fmt::Write as _;
            let _ = write!(&mut data, "{key:?}");
        }
        Key::Dead(_) => data.push_str("Dead"),
        Key::Unidentified(_) => data.push_str("Unidentified"),
    }
    data
}

fn prepare(app: &mut App, window: &dyn Window, active: bool) {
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

#[derive(Default)]
struct ImeState {
    field: Option<NodeId>,
    mode: Option<Mode>,
    area: Option<Rect>,
    context: Option<(u64, usize, usize)>,
    ready: bool,
}

impl ImeState {
    fn reset(&mut self, app: &mut App, window: &dyn Window) {
        app.painter.clear_preedit();
        if self.field.take().is_some() {
            let _ = window.request_ime_update(ImeRequest::Disable);
        }
        self.mode = None;
        self.area = None;
        self.context = None;
        self.ready = false;
    }

    fn sync(&mut self, app: &mut App, window: &dyn Window, field: Option<(NodeId, Mode, &Editor)>) {
        let Some((id, mode, editor)) = field else {
            if self.field.is_some() {
                self.reset(app, window);
            }
            return;
        };
        let area = app
            .painter
            .caret_rect(id)
            .or_else(|| app.painter.visible_rect(id));
        let (anchor, caret) = editor.selection();
        let context = (mode != Mode::Password).then(|| (editor.revision(), anchor, caret));
        if self.field != Some(id) || self.mode != Some(mode) {
            self.reset(app, window);
            let (hint, purpose) = match mode {
                Mode::Text => (ImeHint::NONE, ImePurpose::Normal),
                Mode::Multiline => (ImeHint::MULTILINE, ImePurpose::Normal),
                Mode::Password => (
                    ImeHint::HIDDEN_TEXT | ImeHint::SENSITIVE_DATA,
                    ImePurpose::Password,
                ),
                Mode::Number => (ImeHint::NONE, ImePurpose::Number),
            };
            let mut capabilities = ImeCapabilities::new()
                .with_cursor_area()
                .with_hint_and_purpose();
            let mut request =
                ime_area(area.unwrap_or(Rect::ZERO)).with_hint_and_purpose(hint, purpose);
            if context.is_some() {
                capabilities = capabilities.with_surrounding_text();
                request = request.with_surrounding_text(ime_context(editor.text(), anchor, caret));
            }
            let request =
                ImeEnableRequest::new(capabilities, request).expect("complete IME request");
            // On backends without IME, keyboard text and dead keys still work.
            let _ = window.request_ime_update(ImeRequest::Enable(request));
        } else {
            let area_changed = self.area != area;
            let context_changed = self.context != context;
            if area_changed || context_changed {
                let mut request = if area_changed {
                    ime_area(area.unwrap_or(Rect::ZERO))
                } else {
                    ImeRequestData::default()
                };
                if context_changed && context.is_some() {
                    request =
                        request.with_surrounding_text(ime_context(editor.text(), anchor, caret));
                }
                let _ = window.request_ime_update(ImeRequest::Update(request));
            }
        }
        self.field = Some(id);
        self.mode = Some(mode);
        self.area = area;
        self.context = context;
    }
}

fn ime_context(text: &str, anchor: usize, caret: usize) -> ImeSurroundingText {
    // winit's constructor rejects the exact limit as well.
    let limit = ImeSurroundingText::MAX_TEXT_BYTES - 1;
    let selection = caret.abs_diff(anchor);
    if selection > limit {
        return ImeSurroundingText::new(String::new(), 0, 0).expect("empty IME context");
    }
    let start = text.ceil_char_boundary(anchor.min(caret).saturating_sub((limit - selection) / 2));
    let end = text.floor_char_boundary(start.saturating_add(limit));
    ImeSurroundingText::new(text[start..end].to_owned(), caret - start, anchor - start)
        .expect("bounded IME context on UTF-8 boundaries")
}

fn ime_area(rect: Rect) -> ImeRequestData {
    ImeRequestData::default().with_cursor_area(
        PhysicalPosition::new(rect.x0.round() as i32, rect.y0.round() as i32).into(),
        PhysicalSize::new(
            rect.width().ceil().max(1.0) as u32,
            rect.height().ceil().max(1.0) as u32,
        )
        .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrollbar_capture_keeps_focus_and_never_activates_the_child() -> Result<()> {
        use ui_bytecode::{Content, Function, Op, Package, Program, Site, Style, Template};
        let site = |parent, style| Site {
            parent,
            content: Content::Element {
                kind: Kind::Column,
                style,
                text: String::new(),
                placeholder: String::new(),
                binding: None,
                click: None,
                input: None,
            },
        };
        let mut pane = Style::default();
        let mut child = Style::default();
        pane.property(Default::default(), "overflow", [2, 0, 0, 0])
            .unwrap();
        pane.property(Default::default(), "start", [0; 4]).unwrap();
        child
            .property(Default::default(), "height", [200, 0, 0, 0])
            .unwrap();
        child
            .property(Default::default(), "width", [100, 0, 0, 0])
            .unwrap();
        let package = Package {
            namespace: "scroll".into(),
            permissions: vec![],
            symbols: Default::default(),
            assets: Default::default(),
            window: ui_bytecode::Window {
                title: String::new(),
                width: 100,
                height: 100,
            },
            template: Template {
                sites: vec![site(None, 0), site(Some(0), 1)],
                styles: vec![pane, child],
            },
            program: Program {
                functions: vec![
                    Function {
                        name: "init".into(),
                        arity: 0,
                        registers: 1,
                        code: vec![Op::Int(0, 0), Op::Return(0)],
                        locations: vec![],
                    },
                    Function {
                        name: "update".into(),
                        arity: 2,
                        registers: 2,
                        code: vec![Op::Return(1)],
                        locations: vec![],
                    },
                ],
                init: 0,
                update: 1,
                slots: vec![],
                effects: false,
                subscriptions: None,
                model_schema: String::new(),
            },
        };
        let dir = tempfile::tempdir()?;
        let effects = crate::app::Effects::at("scroll", dir.path())?;
        let mut app = App::new(package, None, 1, effects, "test")?;
        app.scene.nodes[1].click = Some(ui_vm::Value::Int(1));
        app.focused = Some(1);
        prepare_pointer(&mut app, None, true);
        let mut input = Input::default();
        let point = |y| Position::new(95., y);
        let button = |input: &mut Input, app: &mut App, y, state| {
            input.pointer_button(app, None, MouseButton::Left, point(y), state, None)
        };
        let offset = |app: &App| app.painter.access_scroll(1).unwrap().0.y;
        assert_eq!(app.painter.hit_node(95., 10.), Some(2));
        button(&mut input, &mut app, 10., ElementState::Pressed)?;
        assert!(input.pointer.pressed.is_empty());
        assert_eq!(offset(&app), 0.);
        input.pointer_move(&mut app, point(33.5), 1., None)?;
        assert_eq!(offset(&app), 50.);
        button(&mut input, &mut app, 33.5, ElementState::Released)?;
        assert!(input.scrollbar_drag.is_none());
        button(&mut input, &mut app, 90., ElementState::Pressed)?;
        assert_eq!(offset(&app), 100.);
        input.pointer_move(&mut app, Position::new(20., 50.), 1., None)?;
        assert_eq!(offset(&app), 50.);
        input.cancel_pointer(&mut app, 1.)?;
        input.pointer_move(&mut app, point(10.), 1., None)?;
        assert_eq!(offset(&app), 50.);
        button(&mut input, &mut app, 10., ElementState::Pressed)?;
        button(&mut input, &mut app, 10., ElementState::Released)?;
        assert_eq!(offset(&app), 0.);
        assert_eq!(app.focused, Some(1));
        assert_eq!(app.model.int()?, 0);
        Ok(())
    }

    #[test]
    fn ime_context_keeps_multibyte_reversed_selection_in_a_bounded_excerpt() {
        let world = "文".repeat(1700);
        let text = format!("{world}你好{world}");
        let ime = ime_context(&text, world.len() + "你好".len(), world.len());
        assert_eq!(&ime.text()[ime.cursor()..ime.anchor()], "你好");
        assert!(ime.text().len() < ImeSurroundingText::MAX_TEXT_BYTES);
        assert!(ime.text().starts_with('文') && ime.text().ends_with('文'));
    }
}
