use super::*;
use crate::app::{access, input::focus, paint::Painter};

impl Mount {
    fn eligible(
        &self,
        scene: &Scene,
        painter: &Painter,
        occluded: bool,
    ) -> Option<SurfaceGeometry> {
        if self.failure.is_some()
            || occluded
            || scene.blocked(self.node)
            || painter.is_overlay_hidden(self.node)
        {
            return None;
        }
        painter
            .surface_geometry(self.node, false)
            .filter(|g| g.visible)
    }
    fn send(&mut self, event: SurfaceInput<'_>) -> bool {
        self.instance.as_mut().unwrap().get_mut().input(event) == InputDisposition::Consumed
    }
}
impl SurfaceRegistry {
    fn at(&self, scene: &Scene, id: NodeId) -> Option<&Mount> {
        let d = scene.node(id)?.attrs.surface()?;
        self.mounts.get(&self.identity(d)).filter(|m| m.node == id)
    }
    fn by_token(&mut self, token: MountToken) -> Option<&mut Mount> {
        self.mounts
            .values_mut()
            .find(|m| m.token == token && m.failure.is_none())
    }
    pub(in crate::app) fn cancel_capture(&mut self) {
        for m in self.mounts.values_mut() {
            m.cancel_pointer();
        }
    }
    pub(in crate::app) fn text_client(&mut self, token: MountToken) -> Option<&mut dyn TextClient> {
        self.by_token(token)?
            .instance
            .as_mut()?
            .get_mut()
            .text_client()
    }
    pub(in crate::app) fn composition(&mut self, token: MountToken, composing: bool) {
        if let Some(m) = self.by_token(token) {
            m.interaction.composing = composing;
        }
    }
}
impl<B: AppBackend> App<B> {
    pub(in crate::app) fn surface_token(&self, id: NodeId) -> Option<MountToken> {
        self.effects.surfaces.at(&self.scene, id).map(|m| m.token)
    }
    pub(in crate::app) fn interactive_surface(
        &self,
        id: NodeId,
    ) -> Option<(MountToken, SurfaceGeometry)> {
        let r = &self.effects.surfaces;
        let m = r.at(&self.scene, id)?;
        let g = m.eligible(&self.scene, &self.painter, r.occluded)?;
        m.descriptor.focusable.get().then_some((m.token, g))
    }
    pub(in crate::app) fn reconcile_surfaces(&mut self, active: bool) {
        let r = &mut self.effects.surfaces;
        for m in r.mounts.values_mut() {
            if self.focused != Some(m.node)
                && !m.interaction.focused
                && m.interaction.capture.is_none()
                && m.interaction.hover.is_none()
            {
                continue;
            }
            let eligible = active && m.eligible(&self.scene, &self.painter, r.occluded).is_some();
            if !eligible {
                m.cancel_pointer();
                m.interaction.hover = None;
            }
            if eligible
                && self.focused == Some(m.node)
                && m.descriptor.focusable.get()
                && focus::can_focus(&self.scene, &self.painter, m.node)
            {
                if !m.interaction.focused {
                    m.interaction.focused = true;
                    m.send(SurfaceInput::Focus(true));
                }
            } else {
                m.blur();
            }
        }
    }
    pub(in crate::app) fn surface_modifiers(
        &mut self,
        modifiers: Modifiers,
        details: ModifierDetails,
    ) -> bool {
        let Some(id) = self.focused else {
            return false;
        };
        let r = &self.effects.surfaces;
        let Some(m) = r.at(&self.scene, id) else {
            return false;
        };
        m.interaction.focused
            && m.eligible(&self.scene, &self.painter, r.occluded).is_some()
            && m.instance
                .as_ref()
                .unwrap()
                .borrow_mut()
                .input(SurfaceInput::ModifiersChanged(modifiers, details))
                == InputDisposition::Consumed
    }
    pub(in crate::app) fn surface_key(&mut self, token: MountToken, event: SurfaceKey<'_>) -> bool {
        let r = &mut self.effects.surfaces;
        let hidden = r.occluded;
        let Some(m) = r.by_token(token) else {
            return false;
        };
        m.descriptor.focusable.get()
            && (!event.repeat || self.focused == Some(m.node))
            && m.eligible(&self.scene, &self.painter, hidden).is_some()
            && m.send(SurfaceInput::Keyboard(event))
    }
    pub(in crate::app) fn surface_wheel(&mut self, id: NodeId, mut event: SurfaceWheel) -> bool {
        let r = &mut self.effects.surfaces;
        let Some(m) = r.at(&self.scene, id) else {
            return false;
        };
        let Some(g) = m.eligible(&self.scene, &self.painter, r.occluded) else {
            return false;
        };
        event.position = g.local_to_window.inverse() * event.position;
        m.instance
            .as_ref()
            .unwrap()
            .borrow_mut()
            .input(SurfaceInput::Wheel(event))
            == InputDisposition::Consumed
    }
    pub(in crate::app) fn surface_cursor(
        &self,
        hit: Option<NodeId>,
        capture: Option<MountToken>,
        position: Point,
    ) -> Option<(NodeId, Option<Cursor>)> {
        let r = &self.effects.surfaces;
        let m = match capture {
            Some(token) => r
                .mounts
                .values()
                .find(|m| m.token == token && m.interaction.capture.is_some())?,
            None => r.at(&self.scene, hit?)?,
        };
        let g = m.eligible(&self.scene, &self.painter, r.occluded)?;
        let (local, inside) = g.pointer_position(position)?;
        if !inside && capture.is_none() {
            return None;
        }
        Some((m.node, m.instance.as_ref()?.borrow().cursor(local)))
    }
    pub(in crate::app) fn captured(&self, token: MountToken) -> bool {
        self.effects
            .surfaces
            .mounts
            .values()
            .any(|m| m.token == token && m.interaction.capture.is_some())
    }
    pub(in crate::app) fn surface_pointer(
        &mut self,
        hit: Option<NodeId>,
        capture: Option<MountToken>,
        p: SurfacePointer,
    ) -> Option<(MountToken, NodeId)> {
        let r = &mut self.effects.surfaces;
        let mut consumed = None;
        for m in r.mounts.values_mut() {
            if hit != Some(m.node)
                && m.interaction.hover.is_none()
                && m.interaction.capture.is_none()
            {
                continue;
            }
            let Some(g) = m.eligible(&self.scene, &self.painter, r.occluded) else {
                m.cancel_pointer();
                continue;
            };
            let Some((local, inside)) = g.pointer_position(p.position) else {
                m.cancel_pointer();
                continue;
            };
            let inside =
                inside && hit == Some(m.node) && capture.is_none_or(|token| token == m.token);
            if !inside && m.interaction.hover.take().is_some() {
                m.send(SurfaceInput::Pointer(SurfacePointer {
                    position: local,
                    action: PointerAction::Leave,
                    button: None,
                    ..p
                }));
            }
            let captured = capture == Some(m.token) && m.interaction.capture.is_some();
            if !inside && !captured {
                continue;
            }
            let event = SurfacePointer {
                position: local,
                ..p
            };
            if inside && m.interaction.hover.replace(event).is_none() {
                m.send(SurfaceInput::Pointer(SurfacePointer {
                    action: PointerAction::Enter,
                    button: None,
                    ..event
                }));
            }
            if matches!(p.action, PointerAction::Enter | PointerAction::Leave) {
                continue;
            }
            if m.send(SurfaceInput::Pointer(event)) || captured {
                if captured || p.action == PointerAction::Down {
                    m.interaction.capture = (p.buttons != 0).then_some(event);
                }
                consumed = Some((m.token, m.node));
            }
        }
        consumed
    }
    /// Resolve the current public tree, never a snapshot from a previous visual.
    pub fn surface_semantics(&self, id: NodeId) -> Option<(MountToken, SemanticsTree)> {
        let r = &self.effects.surfaces;
        let m = r.at(&self.scene, id)?;
        if self.tools.paused()
            || access::is_private(&self.scene, id)
            || access::ancestry(&self.scene, id).any(|n| n.attrs.a11y_hidden || n.attrs.inert)
        {
            return None;
        }
        let g = m.eligible(&self.scene, &self.painter, r.occluded)?;
        let mut tree = m.instance.as_ref()?.borrow_mut().semantics()?.snapshot();
        if !tree.valid() {
            return None;
        }
        for n in &mut tree.nodes {
            let rect = g.local_to_window.transform_rect_bbox(n.bounds);
            if !rect.is_finite() {
                return None;
            }
            n.bounds = rect.intersect(g.visible_clip);
        }
        Some((m.token, tree))
    }
    pub fn surface_action(&mut self, token: MountToken, action: SemanticsAction) -> Option<NodeId> {
        let m = self
            .effects
            .surfaces
            .mounts
            .values()
            .find(|m| m.token == token)?;
        if action.kind == SemanticsActionKind::Focus
            && (!m.descriptor.focusable.get()
                || !focus::can_focus(&self.scene, &self.painter, m.node))
        {
            return None;
        }
        let (current, tree) = self.surface_semantics(m.node)?;
        if current != token
            || !tree.nodes.iter().any(|n| {
                n.id == action.id && n.actions.contains(&action.kind) && n.bounds.area() > 0.
            })
        {
            return None;
        }
        m.instance
            .as_ref()
            .unwrap()
            .borrow_mut()
            .semantics()
            .is_some_and(|s| s.perform(action) == InputDisposition::Consumed)
            .then_some(m.node)
    }
}
