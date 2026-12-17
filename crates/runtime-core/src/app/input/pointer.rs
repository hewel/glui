use super::keyboard::editor;
use super::state::{Drag, Position, Press, Wheel};
use super::{
    Cursor, ElementState, EventOutcome, Host, HostAction, InputEvent, MouseButton, PointerId,
    PointerKind, TextEndpoint, TextRange, WheelDelta, WheelPhase, focus,
};
use super::{Input, activate, has_handler, prepare, prepare_pointer};
use crate::app::AppBackend;
use crate::app::paint::ScrollbarHit;
use crate::app::{App, Node, NodeId, Scene};
use crate::time::Instant;
use crate::{Point, PointerAction, SurfacePointer, SurfaceWheel, WheelUnit};
use anyhow::{Result, ensure};
use kurbo::Vec2;

fn button_bit(button: MouseButton) -> u32 {
    match button {
        MouseButton::Left => 1,
        MouseButton::Right => 2,
        MouseButton::Middle => 4,
        MouseButton::Other(n @ 0..=2) => 1 << (29 + u32::from(n)),
        MouseButton::Other(n) => 1u32.checked_shl(n.into()).unwrap_or(0),
    }
}

#[derive(Clone, Copy)]
pub struct ScrollbarDrag {
    hit: ScrollbarHit,
    finger: Option<PointerId>,
}

impl Input {
    pub(super) fn sync_surface_capture(&mut self, app: &App<impl AppBackend>) {
        if self.surface_capture.is_some_and(|t| !app.captured(t)) {
            self.surface_capture = None;
            self.held_buttons = 0;
        }
    }

    fn hosted_pointer(
        &mut self,
        app: &mut App<impl AppBackend>,
        position: Position,
        finger: Option<PointerId>,
        button: Option<MouseButton>,
        action: PointerAction,
    ) -> bool {
        if !self.active || app.scene.surface_indices.is_empty() && self.surface_capture.is_none() {
            return false;
        }
        let hit = if action == PointerAction::Leave {
            None
        } else {
            Self::raw_target(app, position)
        };
        // Report the post-event mask, but only commit a press accepted by a surface.
        let mut buttons = self.held_buttons;
        if let Some(b) = button {
            let bit = button_bit(b);
            if bit == 0 {
                return false;
            }
            if action == PointerAction::Down {
                buttons |= bit;
            } else {
                if buttons & bit == 0 {
                    return false;
                }
                buttons &= !bit;
            }
        }
        let event = SurfacePointer {
            pointer: finger.map_or(PointerKind::Mouse, PointerKind::Touch),
            position,
            button,
            buttons,
            modifiers: self.modifiers,
            action,
        };
        let Some((token, id)) = app.surface_pointer(hit, self.surface_capture, event) else {
            self.sync_surface_capture(app);
            return false;
        };
        self.held_buttons = buttons;
        self.surface_capture = (buttons != 0).then_some(token);
        if action == PointerAction::Down {
            self.pointer.reset_click();
            if focus::can_focus(&app.scene, &app.painter, id) {
                self.request_focus(app, Some(id));
            }
        }
        true
    }

    pub fn pointer_event(
        &mut self,
        app: &mut App<impl AppBackend>,
        host: &dyn Host,
        event: InputEvent<'_>,
    ) -> Result<EventOutcome> {
        self.sync_surface_capture(app);
        let mut consumed = false;
        let changed = match event {
            InputEvent::PointerEntered { position, .. } => {
                prepare(app, host, self.active);
                self.hosted_pointer(app, position, None, None, PointerAction::Enter);
                self.update_hover(app, Some(position), host.scale_factor())?
            }
            InputEvent::PointerMoved { position, kind, .. } => {
                prepare(app, host, self.active);
                let finger = kind.finger();
                consumed = self.surface_capture.is_some()
                    || self.scrollbar_drag.is_some()
                    || self.pointer.consumed.iter().any(|&(_, f)| f == finger)
                    || self.pointer.pressed.iter().any(|p| p.finger == finger);
                let changed = self.pointer_move(app, position, host.scale_factor(), finger)?;
                // No handlers ran and no button capture needs reconciliation. In
                // particular, don't sync the focused editor on every mouse sample.
                if !changed && self.pointer.pressed.is_empty() && self.scrollbar_drag.is_none() {
                    self.sync_cursor(app, host);
                    return Ok(EventOutcome::default());
                }
                changed
            }
            InputEvent::PointerLeft { position, kind, .. } => {
                self.pointer_left(app, position, kind, host.scale_factor())?
            }
            InputEvent::PointerButton {
                kind,
                button,
                position,
                state,
                ..
            } => {
                let finger = kind.finger();
                if state == ElementState::Pressed {
                    app.painter.set_focus_visible(false);
                }
                prepare(app, host, self.active);
                let captured = self.surface_capture.is_some()
                    || self.scrollbar_drag.is_some()
                    || self.pointer.consumed.contains(&(button, finger))
                    || self
                        .pointer
                        .pressed
                        .iter()
                        .any(|p| p.is_button(button, finger));
                let changed =
                    self.pointer_button(app, Some(host), button, position, state, finger)?;
                consumed = captured
                    || self.surface_capture.is_some()
                    || self.pointer.consumed.contains(&(button, finger))
                    || self.scrollbar_drag.is_some()
                    || self
                        .pointer
                        .pressed
                        .iter()
                        .any(|p| p.is_button(button, finger));
                changed
            }
            InputEvent::PlatformWheel { raw, delta } => {
                prepare(app, host, self.active);
                let outcome =
                    self.route_wheel(app, delta, raw.phase, host.scale_factor(), Some(raw))?;
                return self.finish_event(app, host, outcome);
            }
            // All sources, including OS momentum, already carry the movement to apply.
            InputEvent::Wheel { delta, phase, .. } => {
                prepare(app, host, self.active);
                let outcome = self.wheel(app, delta, phase, host.scale_factor())?;
                return self.finish_event(app, host, outcome);
            }
            InputEvent::Pinch(delta) if delta.is_finite() && delta != 0.0 => {
                prepare(app, host, self.active);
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
                    consumed = true;
                    app.dispatch(id, "zoom", &step.to_string())?;
                    true
                } else {
                    false
                }
            }
            _ => return Ok(EventOutcome::default()),
        };
        self.finish_event(app, host, EventOutcome::new(changed, consumed))
    }

    pub fn pointer_left(
        &mut self,
        app: &mut App<impl AppBackend>,
        position: Option<Position>,
        kind: PointerKind,
        scale: f64,
    ) -> Result<bool> {
        if let Some(point) = position.or(self.pointer.position) {
            self.hosted_pointer(app, point, kind.finger(), None, PointerAction::Leave);
        }
        if kind.finger().is_some() && self.surface_capture.take().is_some() {
            app.effects.surfaces.cancel_capture();
            self.held_buttons = 0;
        }
        let mut changed = self.update_hover(app, None, scale)?;
        if let PointerKind::Touch(finger) = kind {
            // Normal touch release precedes PointerLeft. A remaining grab was cancelled.
            self.pointer.consumed.retain(|&(_, f)| f != Some(finger));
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
                .filter(|p| p.finger.is_none())
            {
                press.point = position.unwrap_or(press.point);
                changed |= set_drop_target(app, press, None, scale)?;
            }
        }
        Ok(self.sync_drag(app) || changed)
    }

    pub fn sync_cursor(&mut self, app: &App<impl AppBackend>, host: &dyn Host) {
        let icon = if self.scrollbar_drag.is_some()
            || (self.scrollbar_hover.is_some() && self.surface_capture.is_none())
        {
            Cursor::Default
        } else if self.pointer.pressed.is_empty()
            && let Some(position) = self.pointer.position
            && let Some((id, cursor)) =
                app.surface_cursor(self.pointer.hit, self.surface_capture, position)
        {
            cursor.unwrap_or_else(|| super::state::Pointer::node_cursor(&app.scene, id, false))
        } else {
            self.pointer.cursor(&app.scene)
        };
        if icon != self.cursor {
            host.emit(HostAction::SetCursor(icon));
            self.cursor = icon;
        }
    }

    pub fn raw_target(app: &App<impl AppBackend>, position: Position) -> Option<NodeId> {
        app.painter
            .hit_node(position.x, position.y)
            .filter(|&id| !app.scene.blocked(id))
    }

    pub fn pointer_target(app: &App<impl AppBackend>, position: Position) -> Option<NodeId> {
        Self::raw_target(app, position).map(|id| Self::event_target(&app.scene, id))
    }

    fn event_target(scene: &Scene, id: NodeId) -> NodeId {
        // A label or decoration within a control moves with the control's hit area.
        // Use the control's own origin, not the origin of that incidental child.
        focus::ancestors(scene, id)
            .find(|node| {
                node.attrs.surface().is_some_and(|d| d.focusable.get())
                    || node.click.is_some()
                    || node.supports_selection()
                    || !node.attrs.handlers.is_empty()
            })
            .map_or(id, |node| node.id)
    }

    pub fn clear_scrollbar(&mut self, app: &mut App<impl AppBackend>) {
        self.scrollbar_drag = None;
        self.scrollbar_hover = None;
        app.painter.scrollbar_highlight = None;
    }

    pub fn hit_hover(&mut self, app: &mut App<impl AppBackend>, position: Option<Position>) {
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
        if self
            .pointer
            .wheel
            .as_ref()
            .is_some_and(|wheel| Some(wheel.target) != self.pointer.hover)
        {
            self.pointer.wheel = None;
        }
        app.hovered = self.pointer.hover;
    }

    pub fn update_hover(
        &mut self,
        app: &mut App<impl AppBackend>,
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

    pub fn pointer_move(
        &mut self,
        app: &mut App<impl AppBackend>,
        position: Position,
        scale: f64,
        finger: Option<PointerId>,
    ) -> Result<bool> {
        if self.pointer.consumed.iter().any(|&(_, f)| f == finger)
            && !self
                .pointer
                .pressed
                .iter()
                .any(|press| press.finger == finger)
        {
            self.pointer.position = Some(position);
            return Ok(true);
        }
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
            if self.hosted_pointer(app, position, finger, None, PointerAction::Move) {
                return Ok(true);
            }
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
        let mut sync_multi = false;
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
                    node.supports_selection()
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
            if update_drag(app, press, scale)? && press.default && app.focused == Some(press.target)
            {
                let selectable = app.scene.node(press.target).is_some_and(Node::selectable);
                if selectable
                    && let Some((target_id, byte)) = app.painter.selectable_text_target(
                        &app.scene,
                        press.target,
                        position.x,
                        position.y,
                    )
                    && let Some((editor, _)) = editor(&mut self.editors, app, press.target)
                {
                    let (anchor, _) = editor.selection();
                    if target_id != press.target {
                        self.text_selection = Some(TextRange {
                            anchor: TextEndpoint {
                                node: press.target,
                                byte: anchor,
                            },
                            focus: TextEndpoint {
                                node: target_id,
                                byte,
                            },
                        });
                        sync_multi = true;
                    } else {
                        self.text_selection = None;
                        editor.place(byte, true);
                        let (anchor, caret) = editor.selection();
                        app.painter.set_selection(press.target, anchor, caret);
                    }
                } else if let Some(byte) =
                    app.painter
                        .text_position(press.target, position.x, position.y)
                    && let Some((editor, _)) = editor(&mut self.editors, app, press.target)
                {
                    self.text_selection = None;
                    editor.place(byte, true);
                    let (anchor, caret) = editor.selection();
                    app.painter.set_selection(press.target, anchor, caret);
                }
            }
        }
        if sync_multi {
            self.sync_text_selection(app);
        }
        Ok(self.sync_drag(app) || changed)
    }

    pub fn pointer_button(
        &mut self,
        app: &mut App<impl AppBackend>,
        host: Option<&dyn Host>,
        button: MouseButton,
        position: Position,
        state: ElementState,
        finger: Option<PointerId>,
    ) -> Result<bool> {
        let scale = host.map_or(1.0, |host| host.scale_factor());
        let physical_button = button;
        let button = if self.mac
            && finger.is_none()
            && button == MouseButton::Left
            && self.modifiers.control
        {
            MouseButton::Right
        } else {
            button
        };
        let gesture = (physical_button, finger);
        if let Some(i) = self.pointer.consumed.iter().position(|&g| g == gesture) {
            self.pointer.consumed.swap_remove(i);
            if state == ElementState::Released {
                return Ok(true);
            }
        }
        let mut notified = false;
        if state == ElementState::Pressed
            && let Some(layer) = app.scene.top_layer(&app.painter)
        {
            use crate::app::events::OutsidePointer;
            let mut raw = app.painter.hit_node(position.x, position.y);
            let outside = !raw.is_some_and(|id| app.scene.layer_contains(layer, id));
            let mut consume = false;
            if outside && layer.outside != OutsidePointer::Ignore {
                let root = app.scene.nodes[layer.root].id;
                let data = pointer_data(app, root, position, scale);
                let prevented = app.dispatch(root, "pointer_down_outside", &data)?;
                self.outside_press = Some(root);
                notified = true;
                consume = prevented || layer.outside == OutsidePointer::Block;
                if !consume {
                    // A dismissal can replace the entire hit stack, including scrollbars.
                    prepare_pointer(app, host, self.active);
                    raw = app.painter.hit_node(position.x, position.y);
                }
            }
            if consume
                || (app.scene.layers.modal.is_some()
                    && raw.is_none_or(|id| app.scene.layers.outside_modal(app.scene.index[&id])))
            {
                self.pointer.consumed.push(gesture);
                self.pointer.reset_click();
                return Ok(true);
            }
        }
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
        let mut changed = self.update_hover(app, Some(position), scale)? || notified;
        let action = if state == ElementState::Pressed {
            PointerAction::Down
        } else {
            PointerAction::Up
        };
        if self.hosted_pointer(app, position, finger, Some(physical_button), action) {
            return Ok(true);
        }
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
                        .is_some_and(|node| node.supports_selection());
                let drag_target = focus::ancestors(&app.scene, target)
                    .find(|node| {
                        node.attrs.drag_source
                            || node.attrs.handlers.iter().any(|handler| {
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
                        if let Some(id) = focus::pointer_focus(&app.scene, &app.painter, target) {
                            let shift_anchor = self
                                .modifiers
                                .shift
                                .then(|| {
                                    self.text_selection.map(|r| r.anchor).or_else(|| {
                                        let prev = app.focused?;
                                        app.scene.node(prev).filter(|n| n.selectable())?;
                                        let (anchor, _) = self.selection(app, prev)?;
                                        Some(TextEndpoint {
                                            node: prev,
                                            byte: anchor,
                                        })
                                    })
                                })
                                .flatten();
                            if let Some(host) = host
                                && self.ime.field == Some(id)
                                && app.painter.is_composing()
                            {
                                self.ime.reset(app, host);
                            }
                            self.request_focus(app, Some(id));
                            prepare_pointer(app, host, self.active);
                            if let Some(byte) =
                                app.painter.text_position(id, position.x, position.y)
                            {
                                if let Some(anchor) = shift_anchor
                                    && anchor.node != id
                                    && app.scene.node(id).is_some_and(Node::selectable)
                                    && app.painter.layer_scope(&app.scene, anchor.node)
                                        == app.painter.layer_scope(&app.scene, id)
                                {
                                    self.text_selection = Some(TextRange {
                                        anchor,
                                        focus: TextEndpoint { node: id, byte },
                                    });
                                    self.sync_text_selection(app);
                                } else {
                                    let extend = self.modifiers.shift;
                                    self.edit(app, id, |editor, _| {
                                        editor.place(byte, extend);
                                        false
                                    })?;
                                }
                            } else {
                                self.text_selection = None;
                                app.painter.clear_multi_selection();
                            }
                        } else if !focus::ancestors(&app.scene, target).any(|node| {
                            (node.attrs.tab_index < 0 && node.attrs.tab_index != i32::MIN)
                                || node.attrs.modal
                                || app.scene.layers.trap == Some(app.scene.index[&node.id])
                        }) {
                            self.text_selection = None;
                            app.painter.clear_multi_selection();
                            self.request_focus(app, None);
                        }
                    }
                    self.pointer.press(press);
                }
            } else if button == MouseButton::Left
                && app.scene.modal.is_none()
                && app.scene.layers.trap.is_none()
                && app.painter.hit_node(position.x, position.y).is_none()
            {
                self.text_selection = None;
                app.painter.clear_multi_selection();
                self.request_focus(app, None);
                self.pointer.reset_click();
            }
        } else if let Some(mut press) = self.pointer.release(physical_button, finger) {
            let button = press.button;
            changed |= focus::ancestors(&app.scene, press.target).any(|node| {
                node.click.is_some() || node.supports_selection() || !node.attrs.handlers.is_empty()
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
                    prepare_pointer(app, host, self.active);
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
                                prepare_pointer(app, host, self.active);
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
        Ok(self.sync_drag(app) || changed || previous != (app.pressed, app.focused))
    }

    pub fn reconcile_pointer(
        &mut self,
        app: &mut App<impl AppBackend>,
        scale: f64,
    ) -> Result<bool> {
        let mut changed = false;
        self.sync_surface_capture(app);
        self.pointer.prune(&app.scene);
        self.scrollbar_hover = self
            .scrollbar_hover
            .filter(|(id, _)| !app.scene.blocked(*id));
        if self.scrollbar_drag.is_some_and(|d| {
            app.scene.blocked(d.hit.node) || app.painter.is_overlay_hidden(d.hit.node)
        }) {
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
        Ok(self.sync_drag(app) || changed)
    }

    pub fn cancel_pointer(&mut self, app: &mut App<impl AppBackend>, scale: f64) -> Result<()> {
        app.effects.surfaces.cancel_capture();
        self.surface_capture = None;
        self.held_buttons = 0;
        self.clear_drag(app);
        self.pointer.consumed.clear();
        self.pointer.wheel = None;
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

    pub fn update_pressed(&self, app: &mut App<impl AppBackend>) {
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

    pub fn wheel(
        &mut self,
        app: &mut App<impl AppBackend>,
        delta: WheelDelta,
        phase: WheelPhase,
        scale: f64,
    ) -> Result<EventOutcome> {
        self.route_wheel(app, delta, phase, scale, None)
    }

    fn route_wheel(
        &mut self,
        app: &mut App<impl AppBackend>,
        delta: WheelDelta,
        phase: WheelPhase,
        scale: f64,
        raw: Option<SurfaceWheel>,
    ) -> Result<EventOutcome> {
        let previous = self.pointer.wheel.take();
        if phase == WheelPhase::Cancelled {
            return Ok(EventOutcome::default());
        }
        let Some(point) = raw.map(|w| w.position).or(self.pointer.position) else {
            return Ok(EventOutcome::default());
        };
        let browser_zoom = raw.is_some_and(|w| w.modifiers.control);
        let (logical, mut physical) = match delta {
            WheelDelta::LineDelta(x, y) => {
                let logical = Vec2::new(-f64::from(x), -f64::from(y)) * 40.0;
                (logical, logical * scale)
            }
            WheelDelta::PixelDelta(point) => {
                let physical = Vec2::new(-point.x, -point.y);
                (physical / scale, physical)
            }
        };
        if !logical.is_finite() || !physical.is_finite() {
            return Ok(EventOutcome::default());
        }
        let Some(hit) = Self::raw_target(app, point) else {
            return Ok(EventOutcome::default());
        };
        let raw = raw.unwrap_or_else(|| {
            let (delta, unit) = match delta {
                WheelDelta::LineDelta(x, y) => (Point::new(x.into(), y.into()), WheelUnit::Line),
                WheelDelta::PixelDelta(p) => (p, WheelUnit::Pixel),
            };
            SurfaceWheel {
                position: point,
                delta,
                unit,
                phase,
                modifiers: self.modifiers,
            }
        });
        if app.surface_token(hit).is_some()
            && app.painter.surface_hit(hit, point)
            && app.surface_wheel(hit, raw)
        {
            return Ok(EventOutcome::new(true, true));
        }
        if browser_zoom {
            return Ok(EventOutcome::default());
        }
        let id = Self::event_target(&app.scene, hit);
        let mut dispatched = false;
        if has_handler(&app.scene, id, "wheel") {
            let mut wheel = previous
                .filter(|wheel| wheel.target == id && phase != WheelPhase::Started)
                .unwrap_or_else(|| Wheel::new(id));
            let (x, y) = wheel.step(logical);
            dispatched = (x, y) != (0, 0);
            // Until a listener declines, hold skipped samples for its next decision.
            // Once bubbling, pass even subpixel samples straight through to Painter.
            if dispatched {
                wheel.bubbling = !app.dispatch(id, "wheel", &format!("{x},{y}"))?;
                physical += std::mem::take(&mut wheel.pending);
            } else if !wheel.bubbling {
                wheel.pending += physical;
            }
            let bubble = wheel.bubbling;
            if phase != WheelPhase::Ended {
                self.pointer.wheel = Some(wheel);
            }
            if !bubble {
                return Ok(EventOutcome::new(dispatched, logical != Vec2::ZERO));
            }
        }
        let moved = app
            .painter
            .scroll_xy_at(point.x, point.y, physical.x, physical.y);
        if moved {
            self.reveal = false;
            self.update_hover(app, Some(point), scale)?;
        }
        Ok(EventOutcome::new(dispatched || moved, moved))
    }
}

impl Input {
    /// Keep the grab live between smoke frames, just as in a native host.
    pub fn drag_to<B: AppBackend>(
        &mut self,
        app: &mut App<B>,
        from: NodeId,
        to: NodeId,
    ) -> Result<()> {
        prepare_pointer(app, None, true);
        let (x, y) = app.painter.center(from);
        let start = Position::new(x, y);
        let is_over = |app: &App<B>, id, point| {
            Input::raw_target(app, point)
                .is_some_and(|hit| focus::ancestors(&app.scene, hit).any(|node| node.id == id))
        };
        ensure!(
            is_over(app, from, start),
            "drag source is not visible and hittable"
        );
        self.pointer_button(
            app,
            None,
            MouseButton::Left,
            start,
            ElementState::Pressed,
            None,
        )?;
        self.settle_headless(app)?;
        prepare_pointer(app, None, true);
        let (x, y) = app.painter.center(to);
        let end = Position::new(x, y);
        ensure!(
            is_over(app, to, end),
            "drag destination is not visible and hittable"
        );
        self.pointer_move(app, end, 1.0, None)?;
        ensure!(
            self.pointer
                .pressed
                .iter()
                .any(|press| press.drag == Drag::Started),
            "drag did not start (source and destination must be more than 4 px apart)"
        );
        Ok(())
    }

    pub fn end_drag(&mut self, app: &mut App<impl AppBackend>, cancelled: bool) -> Result<()> {
        if cancelled {
            self.cancel_pointer(app, 1.0)?;
        } else if let Some(end) = self.pointer.position {
            self.pointer_button(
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
}

fn local(app: &App<impl AppBackend>, id: NodeId, point: Position, scale: f64) -> (f64, f64) {
    app.painter
        .local_position(id, point.x, point.y)
        .unwrap_or((point.x / scale, point.y / scale))
}

pub fn pointer_data(app: &App<impl AppBackend>, id: NodeId, point: Position, scale: f64) -> String {
    let (x, y) = local(app, id, point, scale);
    format!("{x},{y}")
}

fn dispatch_pointer(
    app: &mut App<impl AppBackend>,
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

fn logical(physical: f64, scale: f64) -> i64 {
    (physical / scale).round() as i64
}

pub fn context_menu(
    app: &mut App<impl AppBackend>,
    id: NodeId,
    point: Position,
    scale: f64,
) -> Result<()> {
    if has_handler(&app.scene, id, "context_menu") {
        app.dispatch(
            id,
            "context_menu",
            &format!("{},{}", logical(point.x, scale), logical(point.y, scale)),
        )?;
    }
    Ok(())
}

pub fn press_blocked(app: &App<impl AppBackend>, press: &Press) -> bool {
    app.scene.blocked(press.target)
        || app.painter.is_overlay_hidden(press.target)
        || (press.drag_target != press.target && app.scene.blocked(press.drag_target))
}

fn dispatch_drag(
    app: &mut App<impl AppBackend>,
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

pub fn drop_target(app: &App<impl AppBackend>, press: &Press) -> Option<NodeId> {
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

pub fn set_drop_target(
    app: &mut App<impl AppBackend>,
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
fn update_drag(app: &mut App<impl AppBackend>, press: &mut Press, scale: f64) -> Result<bool> {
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

fn finish_drag(
    app: &mut App<impl AppBackend>,
    press: &mut Press,
    scale: f64,
    cancelled: bool,
) -> Result<()> {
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

fn cancel_press(app: &mut App<impl AppBackend>, mut press: Press, scale: f64) -> Result<()> {
    dispatch_pointer(app, press.target, "pointer_cancel", press.point, scale)?;
    finish_drag(app, &mut press, scale, true)
}
