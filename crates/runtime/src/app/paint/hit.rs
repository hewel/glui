use kurbo::{Point, Rect, Vec2};

use super::layout::hit_shape;
use super::{Kind, NodeId, PaintedNode, Painter, Scene, content_rect, positive};

#[derive(Clone, Copy)]
pub(in crate::app) struct ScrollbarHit {
    pub node: NodeId,
    pub vertical: bool,
    pub on_thumb: bool,
    pub grab_offset: f64,
}

impl Painter {
    pub(in crate::app) fn scroll_at(&mut self, x: f64, y: f64, dy: f64) -> bool {
        self.scroll_at_point(x, y, Vec2::new(0.0, dy))
    }

    pub(in crate::app) fn scroll_xy_at(&mut self, x: f64, y: f64, dx: f64, dy: f64) -> bool {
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

    pub(crate) fn access_selection(&self, id: NodeId) -> Option<(usize, usize)> {
        self.selection
            .filter(|selected| selected.0 == id)
            .map(|(_, anchor, caret)| (anchor, caret))
    }

    pub(in crate::app) fn scroll_range(&self, id: NodeId) -> Option<(Vec2, Vec2, Vec2)> {
        let item = self.nodes.get(&id).filter(|item| item.scroll_enabled)?;
        Some((item.scroll, item.scroll_min, item.scroll_max))
    }

    pub(crate) fn access_scroll(&self, id: NodeId) -> Option<(Vec2, Vec2)> {
        let (offset, min, max) = self.scroll_range(id)?;
        Some((offset, max + min))
    }

    pub(in crate::app) fn scroll_to(&mut self, id: NodeId, x: i64, y: i64) -> bool {
        let Some(item) = self.nodes.get_mut(&id).filter(|item| item.scroll_enabled) else {
            return false;
        };
        let scale = self.viewport.unwrap().1;
        let previous = item.scroll;
        item.scroll = Vec2::new(x as f64 * scale, y as f64 * scale);
        item.clamp_scroll();
        if item.scroll != previous {
            self.update_visible();
        }
        true
    }

    pub(crate) fn access_scroll_by(&mut self, id: NodeId, delta: Vec2) -> bool {
        let Some(item) = self.nodes.get_mut(&id) else {
            return false;
        };
        if !item.scroll_by(delta) {
            return false;
        }
        self.update_visible();
        true
    }

    pub(in crate::app) fn reveal(&mut self, id: NodeId) {
        if self.is_overlay_hidden(id) {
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
            let rect = (self.world_transform(item).inverse() * self.world_transform(target))
                .transform_rect_bbox(target.rect);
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

    pub(in crate::app) fn drag_scroll_velocity(
        &self,
        id: NodeId,
        point: Point,
        wheel: bool,
    ) -> Option<Vec2> {
        let item = self.nodes.get(&id)?;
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

    pub(in crate::app) fn visible_rect(&self, id: NodeId) -> Option<Rect> {
        let item = self.nodes.get(&id)?;
        let visible = item.visual_rect.intersect(item.clip);
        positive(visible).then_some(visible)
    }

    pub(in crate::app) fn caret_rect(&self, id: NodeId) -> Option<Rect> {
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

    pub(in crate::app) fn local_position(&self, id: NodeId, x: f64, y: f64) -> Option<(f64, f64)> {
        let item = self.nodes.get(&id)?;
        let point = self.world_transform(item).inverse() * Point::new(x, y);
        let scale = self.viewport?.1;
        Some((point.x / scale, point.y / scale))
    }

    pub(in crate::app) fn text_position(&self, id: NodeId, x: f64, y: f64) -> Option<usize> {
        let item = self
            .nodes
            .get(&id)
            .filter(|item| item.kind == Some(Kind::Input) || item.selectable)?;
        Some(
            item.label
                .realized()?
                .at_point(self.world_transform(item).inverse() * Point::new(x, y)),
        )
    }

    pub(in crate::app) fn vertical_text_position(
        &self,
        id: NodeId,
        byte: usize,
        lines: i32,
    ) -> Option<usize> {
        let item = self
            .nodes
            .get(&id)
            .filter(|item| item.kind == Some(Kind::Input) || item.selectable)?;
        Some(item.label.realized()?.move_lines(byte, lines))
    }

    pub(in crate::app) fn horizontal_text_position(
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
        if !positive(item.visual_rect)
            || !item.clip.contains(point)
            || !hit_shape(item, point, scale)
        {
            return false;
        }
        let mut cursor = item.clip_parent;
        while let Some(parent) = cursor {
            let item = &self.nodes[&parent];
            if !hit_shape(item, point, scale) {
                return false;
            }
            cursor = item.clip_parent;
        }
        true
    }

    pub(crate) fn hit(&self, x: f64, y: f64) -> Option<NodeId> {
        self.hit_in(true, x, y)
    }

    pub(in crate::app) fn hit_node(&self, x: f64, y: f64) -> Option<NodeId> {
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
            if (!interactive || item.interactive) && self.contains_item(item, point, scale) {
                return Some(entry.id);
            }
        }
        None
    }

    pub(in crate::app) fn hit_scrollbar(
        &self,
        scene: &Scene,
        x: f64,
        y: f64,
    ) -> Option<ScrollbarHit> {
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

    pub(in crate::app) fn drag_scrollbar(&mut self, hit: ScrollbarHit, x: f64, y: f64) {
        let Some(item) = self.nodes.get(&hit.node) else {
            return;
        };
        let scale = self.viewport.unwrap().1;
        let Some(bar) = item.scrollbar(hit.vertical, scale, false) else {
            return;
        };
        let local = item.inverse * Point::new(x, y);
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

    pub(crate) fn center(&self, id: NodeId) -> (f64, f64) {
        let item = &self.nodes[&id];
        let point = self.world_transform(item) * item.rect.center();
        (point.x, point.y)
    }
}
