use kurbo::{Point, Rect, Vec2};

use super::layout::hit_shape;
use super::{Kind, NodeId, PaintedNode, Painter, Scene, content_rect, positive};

use super::layout::try_inverse;

#[derive(Clone, Copy)]
pub struct ScrollbarHit {
    pub node: NodeId,
    pub vertical: bool,
    pub on_thumb: bool,
    pub grab_offset: f64,
}

impl crate::SurfaceGeometry {
    pub(in crate::app) fn pointer_position(&self, point: Point) -> Option<(Point, bool)> {
        let local = try_inverse(self.local_to_window)? * point;
        let (w, h) = self.content_size_px;
        let inside = self.visible_clip.contains(point)
            && Rect::new(0., 0., w.into(), h.into()).contains(local);
        Some((local, inside))
    }
}

impl Painter {
    pub fn scroll_at(&mut self, x: f64, y: f64, dy: f64) -> bool {
        self.scroll_at_point(x, y, Vec2::new(0.0, dy))
    }

    pub fn scroll_xy_at(&mut self, x: f64, y: f64, dx: f64, dy: f64) -> bool {
        if dx == 0.0 {
            self.scroll_at(x, y, dy)
        } else {
            self.scroll_at_point(x, y, Vec2::new(dx, dy))
        }
    }

    fn scroll_at_point(&mut self, x: f64, y: f64, delta: Vec2) -> bool {
        let Some(mut id) = self.hit_node(x, y) else {
            return false;
        };
        let mut delta = delta;
        let mut moved = false;
        loop {
            let item = self.nodes.get_mut(&id).unwrap();
            if item.inert || item.outside_modal {
                return moved;
            }
            if item.kind == Some(Kind::Input) && item.multiline && delta.y != 0.0 {
                let content = content_rect(item, self.viewport.unwrap().1);
                if let Some(label) = item.label.realize() {
                    let consumed = label.scroll_by(content, delta.y);
                    moved |= consumed != 0.0;
                    delta.y -= consumed;
                }
            }
            if delta == Vec2::ZERO {
                return moved;
            }
            if self.access_scroll_by(id, delta) {
                return true;
            }
            let Some(parent) = self.nodes[&id].parent else {
                return moved;
            };
            id = parent;
        }
    }

    pub fn access_selection(&self, id: NodeId) -> Option<(usize, usize)> {
        if let Some(&(_, anchor, caret)) = self.multi_selection.iter().find(|s| s.0 == id) {
            return Some((anchor, caret));
        }
        self.selection
            .filter(|selected| selected.0 == id)
            .map(|(_, anchor, caret)| (anchor, caret))
    }

    pub fn scroll_range(&self, id: NodeId) -> Option<(Vec2, Vec2, Vec2)> {
        let item = self.nodes.get(&id).filter(|item| item.scroll_enabled)?;
        Some((item.scroll, item.scroll_min, item.scroll_max))
    }

    pub fn access_scroll(&self, id: NodeId) -> Option<(Vec2, Vec2)> {
        let (offset, min, max) = self.scroll_range(id)?;
        Some((offset, max + min))
    }

    pub fn scroll_to(&mut self, id: NodeId, x: i64, y: i64) -> bool {
        let Some(item) = self
            .nodes
            .get_mut(&id)
            .filter(|item| item.scroll_enabled && !item.inert)
        else {
            return false;
        };
        let scale = self.viewport.unwrap().1;
        let previous = item.scroll;
        item.scroll = Vec2::new(x as f64 * scale, y as f64 * scale);
        item.clamp_scroll();
        if item.scroll != previous {
            self.update_visible(None);
        }
        true
    }

    pub fn access_scroll_by(&mut self, id: NodeId, delta: Vec2) -> bool {
        let Some(item) = self.nodes.get_mut(&id) else {
            return false;
        };
        if item.inert || !item.scroll_by(delta) {
            return false;
        }
        self.update_visible(None);
        true
    }

    pub fn reveal(&mut self, id: NodeId) {
        if self.is_overlay_hidden(id) || self.nodes.get(&id).is_some_and(|item| item.inert) {
            return;
        }
        let mut parent = self
            .nodes
            .get(&id)
            .filter(|item| item.anchor_attr.is_none())
            .and_then(|item| item.parent);
        while let Some(ancestor) = parent {
            let item = &self.nodes[&ancestor];
            parent = item.parent.filter(|_| item.anchor_attr.is_none());
            if !item.scroll_enabled {
                continue;
            }
            let target = &self.nodes[&id];
            let Some(inverse) = try_inverse(self.world_transform(item)) else {
                continue;
            };
            let rect = (inverse * self.world_transform(target)).transform_rect_bbox(target.rect);
            let reveal = |lo: f64, hi: f64, span: f64| {
                if lo < 0.0 || hi - lo > span {
                    lo
                } else {
                    (hi - span).max(0.0)
                }
            };
            let delta = Vec2::new(
                reveal(rect.x0, rect.x1, item.rect.width()),
                reveal(rect.y0, rect.y1, item.rect.height()),
            );
            self.access_scroll_by(ancestor, delta);
        }
    }

    pub fn drag_scroll_velocity(&self, id: NodeId, point: Point, wheel: bool) -> Option<Vec2> {
        let item = self
            .nodes
            .get(&id)
            .filter(|item| !item.inert && !item.outside_modal)?;
        let virtualized = wheel && item.style.overflow == crate::app::style::Overflow::Clip;
        if !virtualized && !(item.scroll_enabled && item.scroll_min != item.scroll_max) {
            return None;
        }
        let rect = self.visible_rect(id)?;
        let scale = self.viewport?.1;
        let speed = |at: f64, lo: f64, hi: f64| {
            let zone = (36. * scale).min((hi - lo) * 0.25);
            let start = (1. - (at - lo) / zone).clamp(0., 1.);
            let end = (1. - (hi - at) / zone).clamp(0., 1.);
            540. * (end - start)
        };
        let mut velocity = Vec2::ZERO;
        if rect.contains(point) {
            if virtualized || item.scroll_min.x != item.scroll_max.x {
                velocity.x = speed(point.x, rect.x0, rect.x1);
            }
            if virtualized || item.scroll_min.y != item.scroll_max.y {
                velocity.y = speed(point.y, rect.y0, rect.y1);
            }
        }
        Some(velocity)
    }

    pub fn visible_rect(&self, id: NodeId) -> Option<Rect> {
        let item = self.nodes.get(&id)?;
        let visible = item.visual_rect.intersect(item.clip);
        positive(visible).then_some(visible)
    }

    pub fn caret_rect(&self, id: NodeId) -> Option<Rect> {
        let item = self.nodes.get(&id)?;
        let label = item.label.realized()?;
        let rect = self
            .preedit
            .as_ref()
            .filter(|p| p.id == id)
            .and_then(|p| p.caret)
            .or(label.caret)?;
        let scale = self.viewport?.1;
        let rect = item
            .transform
            .transform_rect_bbox(rect.intersect(content_rect(item, scale)))
            .intersect(item.clip);
        positive(rect).then_some(rect)
    }

    pub(in crate::app) fn surface_hit(&self, id: NodeId, point: Point) -> bool {
        self.surface_geometry(id, false)
            .filter(|g| g.visible)
            .and_then(|g| g.pointer_position(point))
            .is_some_and(|(_, inside)| inside)
    }

    pub fn local_position(&self, id: NodeId, x: f64, y: f64) -> Option<(f64, f64)> {
        let item = self.nodes.get(&id)?;
        let inverse = try_inverse(self.world_transform(item))?;
        let point = inverse * Point::new(x, y);
        let scale = self.viewport?.1;
        Some((point.x / scale, point.y / scale))
    }

    pub fn text_position(&self, id: NodeId, x: f64, y: f64) -> Option<usize> {
        let item = self
            .nodes
            .get(&id)
            .filter(|item| item.kind == Some(Kind::Input) || item.selectable)?;
        let inverse = try_inverse(self.world_transform(item))?;
        Some(item.label.realized()?.at_point(inverse * Point::new(x, y)))
    }

    pub(crate) fn layer_scope(&self, scene: &Scene, mut id: NodeId) -> Option<NodeId> {
        loop {
            let item = self.nodes.get(&id)?;
            if item.popup || scene.node(id).is_some_and(|n| n.attrs.modal) {
                return Some(id);
            }
            id = item.parent?;
        }
    }

    /// Resolve the target selectable `Kind::Text` node and byte offset while
    /// drag-selecting across multiple text blocks inside the same layer scope.
    pub fn selectable_text_target(
        &self,
        scene: &Scene,
        anchor: NodeId,
        x: f64,
        y: f64,
    ) -> Option<(NodeId, usize)> {
        let point = Point::new(x, y);
        let scale = self.viewport.map_or(1.0, |(_, scale)| scale);
        let scope = self.layer_scope(scene, anchor);

        // 1. Direct hit on any visible selectable text node in the same layer scope.
        for &entry in self.visible.iter().rev() {
            let item = self.nodes.get_slot(entry.slot, entry.id);
            if item.selectable
                && !item.inert
                && !scene.blocked(entry.id)
                && self.layer_scope(scene, entry.id) == scope
                && self.contains_item(item, point, scale)
                && let Some(byte) = self.text_position(entry.id, x, y)
            {
                return Some((entry.id, byte));
            }
        }

        // 2. Pointer in a gap/margin/above/below selectable blocks: pick the
        // visually nearest selectable text block in the same column & layer.
        let mut best: Option<(f64, NodeId, Rect)> = None;
        for &entry in &self.visible {
            let item = self.nodes.get_slot(entry.slot, entry.id);
            if !item.selectable
                || item.inert
                || scene.blocked(entry.id)
                || !positive(item.visual_rect)
                || item.label.realized().is_none()
                || self.layer_scope(scene, entry.id) != scope
            {
                continue;
            }
            let r = item.visual_rect;
            let col = {
                let mut parent = item.parent;
                if let Some(pid) = parent
                    && self
                        .nodes
                        .get(&pid)
                        .is_some_and(|p| p.kind == Some(Kind::Row))
                {
                    parent = self.nodes[&pid].parent.or(parent);
                }
                parent
                    .and_then(|pid| self.nodes.get(&pid))
                    .map(|p| p.visual_rect)
                    .filter(|pr| positive(*pr))
                    .unwrap_or(r)
            };
            let dx_col = if x < col.x0 {
                col.x0 - x
            } else if x > col.x1 {
                x - col.x1
            } else {
                0.0
            };
            let dy = if y < r.y0 {
                r.y0 - y
            } else if y > r.y1 {
                y - r.y1
            } else {
                0.0
            };
            let dx = if x < r.x0 {
                r.x0 - x
            } else if x > r.x1 {
                x - r.x1
            } else {
                0.0
            };
            let score = dx_col * 4.0 + dy * 2.0 + dx * 0.01;
            if best.is_none_or(|(best_score, ..)| score < best_score) {
                best = Some((score, entry.id, r));
            }
        }
        let (_, id, r) = best?;
        let byte = if y < r.y0 {
            0
        } else if y > r.y1 {
            scene.node(id)?.text.len()
        } else {
            self.text_position(id, x, y)?
        };
        Some((id, byte))
    }

    pub fn vertical_text_position(&self, id: NodeId, byte: usize, lines: i32) -> Option<usize> {
        let item = self
            .nodes
            .get(&id)
            .filter(|item| item.kind == Some(Kind::Input) || item.selectable)?;
        Some(item.label.realized()?.move_lines(byte, lines))
    }

    pub fn horizontal_text_position(
        &self,
        id: NodeId,
        anchor: usize,
        caret: usize,
        direction: i32,
        word: bool,
        extend: bool,
    ) -> Option<usize> {
        let item = self
            .nodes
            .get(&id)
            .filter(|item| item.kind == Some(Kind::Input) || item.selectable)?;
        item.label
            .realized()?
            .move_horizontal(anchor, caret, direction, word, extend)
    }

    fn contains_item(&self, item: &PaintedNode, point: Point, scale: f64) -> bool {
        let inside = |item: &PaintedNode| {
            hit_shape(item, point, scale)
                && self
                    .motion_clip(item)
                    .is_none_or(|r| r.contains(item.inverse * point))
        };
        if !positive(item.visual_rect) || !item.clip.contains(point) || !inside(item) {
            return false;
        }
        let mut cursor = item.clip_parent;
        while let Some(parent) = cursor {
            let item = &self.nodes[&parent];
            if !inside(item) {
                return false;
            }
            cursor = item.clip_parent;
        }
        true
    }

    pub fn hit(&self, x: f64, y: f64) -> Option<NodeId> {
        self.hit_in(true, x, y)
    }

    pub fn hit_node(&self, x: f64, y: f64) -> Option<NodeId> {
        self.hit_in(false, x, y)
    }

    fn hit_in(&self, interactive: bool, x: f64, y: f64) -> Option<NodeId> {
        if !self.bounds.contains((x, y)) {
            return None;
        }
        let point = Point::new(x, y);
        let scale = self.viewport.map_or(1.0, |(_, scale)| scale);
        for &entry in self.visible.iter().rev() {
            let item = self.nodes.get_slot(entry.slot, entry.id);
            if !item.inert
                && (!interactive || item.interactive)
                && self.contains_item(item, point, scale)
            {
                return Some(entry.id);
            }
        }
        None
    }

    pub fn hit_scrollbar(&self, scene: &Scene, x: f64, y: f64) -> Option<ScrollbarHit> {
        let point = Point::new(x, y);
        if !self.bounds.contains(point) {
            return None;
        }
        let (_, scale) = self.viewport?;
        for &entry in self.visible.iter().rev() {
            let node = entry.id;
            let item = self.nodes.get_slot(entry.slot, node);
            if !item.has_scrollbars()
                || !self.contains_item(item, point, scale)
                || scene.blocked(node)
            {
                continue;
            }
            let local = item.inverse * point;
            for vertical in [true, false] {
                let Some(bar) = item.scrollbar(vertical, scale, false) else {
                    continue;
                };
                if !bar.hit_strip.contains(local) {
                    continue;
                }
                let top = self.hit_node(x, y)?;
                if !(item.index..item.subtree_end).contains(&self.nodes[&top].index) {
                    break;
                }
                let offset = if bar.vertical {
                    local.y - bar.thumb_rect.y0
                } else {
                    local.x - bar.thumb_rect.x0
                };
                let length = bar.track_len - bar.track_travel;
                let on_thumb = (0.0..length).contains(&offset);
                return Some(ScrollbarHit {
                    node,
                    vertical,
                    on_thumb,
                    grab_offset: if on_thumb { offset } else { length / 2. },
                });
            }
        }
        None
    }

    pub fn drag_scrollbar(&mut self, hit: ScrollbarHit, x: f64, y: f64) {
        let Some(item) = self.nodes.get(&hit.node) else {
            return;
        };
        let scale = self.viewport.unwrap().1;
        let Some(bar) = item.scrollbar(hit.vertical, scale, false) else {
            return;
        };
        let Some(inverse) = try_inverse(self.world_transform(item)) else {
            return;
        };
        let local = inverse * Point::new(x, y);
        let axis = if hit.vertical { local.y } else { local.x };
        let start = (axis - hit.grab_offset - bar.track_start).clamp(0., bar.track_travel);
        let target = bar.scroll_min + start / bar.track_travel * (bar.scroll_max - bar.scroll_min);
        let delta = if hit.vertical {
            Vec2::new(0., target - item.scroll.y)
        } else {
            Vec2::new(target - item.scroll.x, 0.)
        };
        self.access_scroll_by(hit.node, delta);
    }

    pub fn center(&self, id: NodeId) -> (f64, f64) {
        let item = &self.nodes[&id];
        let point = self.world_transform(item) * item.rect.center();
        (point.x, point.y)
    }
}
