use kurbo::{Affine, Point, Rect, Vec2};

use super::{Kind, NodeId, PaintedNode, Painter, Resolved, Scene, TextWrap};
use crate::app::paint::{NodeRef, Shaper, text};

pub(in crate::app::paint) fn content_rect(item: &PaintedNode, scale: f64) -> Rect {
    content_rect_parts(item.rect, &item.style, scale)
}

pub(in crate::app::paint) fn content_rect_parts(rect: Rect, style: &Resolved, scale: f64) -> Rect {
    let p = style.padding;
    let [top, right, bottom, left] = style.border_px(scale as f32).map(f64::from);
    let x = rect.x0 + f64::from(p.left) * scale + left;
    let y = rect.y0 + f64::from(p.top) * scale + top;
    Rect::new(
        x,
        y,
        (rect.x1 - f64::from(p.right) * scale - right).max(x),
        (rect.y1 - f64::from(p.bottom) * scale - bottom).max(y),
    )
}

pub(in crate::app::paint) fn positive(rect: Rect) -> bool {
    rect.width() > 0.0 && rect.height() > 0.0
}

pub(in crate::app::paint) fn hit_shape(item: &PaintedNode, point: Point, scale: f64) -> bool {
    let local = item.inverse * point;
    if item.style.radius != [0.0; 4] {
        item.style.box_shape(item.rect, scale).contains(local)
    } else {
        item.rect.contains(local)
    }
}

impl Painter {
    pub(super) fn update_geometry(&mut self, scene: &Scene) {
        self.profile()
            .count(|c| c.geometry_visits += self.order.len() as u64);
        for index in (0..self.order.len()).rev() {
            self.refresh_bounds(
                self.nodes
                    .get_slot(self.order_slots[index], self.order[index]),
            );
        }
        self.update_visible(Some(scene));
    }

    // Child bounds already include their local transforms. A clipping
    // container bounds its descendants regardless of their scroll offset.
    // Cell lets us update both cached bounds through the same lookup while
    // reading children from the store. Only changed bounds propagate upward.
    pub(super) fn refresh_bounds(&self, item: &PaintedNode) -> Option<NodeId> {
        let scale = self.viewport.unwrap().1;
        let paint_bounds = item.local_paint_bounds(scale);
        let mut bounds = paint_bounds;
        if !item.clips {
            let mut child = item.index + 1;
            while child < item.subtree_end {
                let next = self
                    .nodes
                    .get_slot(self.order_slots[child], self.order[child]);
                if next.anchor_attr.is_none() {
                    bounds = bounds.union(next.subtree_bounds.get());
                }
                child = next.subtree_end;
            }
        }
        let bounds = item.local_transform(scale).transform_rect_bbox(bounds);
        item.paint_bounds.set(paint_bounds);
        if bounds == item.subtree_bounds.get() {
            return None;
        }
        item.subtree_bounds.set(bounds);
        item.parent
    }

    // Offscreen rows do not maintain world geometry on every wheel event.
    // Focus reveal and captured pointers still need exact unculled coordinates.
    pub(in crate::app::paint) fn world_transform(&self, item: &PaintedNode) -> Affine {
        if positive(item.clip) {
            return item.transform;
        }
        let mut transform = item.local_transform(self.viewport.unwrap().1);
        let mut parent = item.parent;
        while let Some(id) = parent {
            let ancestor = &self.nodes[&id];
            transform = Affine::translate(-ancestor.scroll) * transform;
            if positive(ancestor.clip) {
                return ancestor.transform * transform;
            }
            transform = ancestor.local_transform(self.viewport.unwrap().1) * transform;
            parent = ancestor.parent;
        }
        transform
    }

    pub(in crate::app::paint) fn update_visible(&mut self, scene: Option<&Scene>) {
        self.anchor_reflow = false;
        self.projection = self.projection.wrapping_add(1);
        let _visibility = self.profile().enter(crate::app::Stage::Visibility);
        let scale = self.viewport.unwrap().1;
        // sync_tree may have compacted the store since the last projection.
        for entry in self.visible.drain(..) {
            if let Some(item) = self.nodes.get_mut(&entry.id) {
                item.clip = Rect::ZERO;
            }
        }
        self.collect_visible(0..self.order.len(), Affine::IDENTITY, scale);
        // Outside anchors are blocked by resolve_anchors. Collect the active
        // modal after all base content, including legacy absolute popups.
        if let Some(start) = self.modal.filter(|&i| i != 0) {
            let modal = self
                .nodes
                .get_slot(self.order_slots[start], self.order[start]);
            if modal.anchor_attr.is_none() {
                let parent = &self.nodes[&modal.parent.unwrap()];
                let base = self.world_transform(parent) * Affine::translate(-parent.scroll);
                self.collect_visible(start..modal.subtree_end, base, scale);
            }
        }
        self.position_overlays(scene, scale);
        for &entry in &self.visible {
            self.nodes
                .get_slot_mut(entry.slot, entry.id)
                .fit_label(&mut self.shaper, scale);
        }
        self.assets.start_pending();
    }

    // Each overlay starts a fresh viewport clip. Skip nested overlays here;
    // the dependency plan visits them once their targets have world geometry.
    pub(super) fn collect_visible(
        &mut self,
        range: std::ops::Range<usize>,
        base: Affine,
        scale: f64,
    ) {
        let mut popups = Vec::new();
        let mut index = range.start;
        let mut cached_parent = None;
        let mut inherited = (Affine::IDENTITY, self.bounds, None);
        while index < range.end {
            let id = self.order[index];
            let slot = self.order_slots[index];
            let current = self.nodes.get_slot(slot, id);
            if (current.anchor_attr.is_some() && (index != range.start || index == 0))
                || (Some(index) == self.modal && index != range.start)
            {
                index = current.subtree_end;
                continue;
            }
            let (base, clip, clip_parent) = if index == range.start {
                (base, self.bounds, None)
            } else {
                // Culled subtrees often leave a long run of siblings.
                if current.parent != cached_parent {
                    cached_parent = current.parent;
                    inherited = if let Some(parent) = cached_parent {
                        let parent = &self.nodes[&parent];
                        let base = parent.transform * Affine::translate(-parent.scroll);
                        if parent.clips {
                            (
                                base,
                                parent.clip.intersect(parent.visual_rect),
                                cached_parent,
                            )
                        } else {
                            (base, parent.clip, parent.clip_parent)
                        }
                    } else {
                        (Affine::IDENTITY, self.bounds, None)
                    };
                }
                inherited
            };
            if current.style.scale == Some(0.0)
                || !positive(clip)
                || !positive(
                    base.transform_rect_bbox(current.subtree_bounds.get())
                        .intersect(clip),
                )
            {
                index = current.subtree_end;
                continue;
            }
            index += 1;
            if current.popup && current.anchor_attr.is_none() {
                popups.push(self.visible.len());
            }
            self.visible.push(NodeRef { id, slot });
            let transform = base * current.local_transform(scale);
            let item = self.nodes.get_slot_mut(slot, id);
            item.transform = transform;
            item.inverse = transform.inverse();
            item.visual_rect = transform.transform_rect_bbox(item.rect);
            item.clip = clip;
            if let Some(slot) = &item.asset {
                self.assets
                    .request_resolution(slot, content_rect(item, scale), transform);
            }
            item.clip_parent = clip_parent;
        }
        // Paint and hit-test floating controls last within their enclosing
        // clip, opacity group or portal layer. Leave layout and tab order alone.
        for start in popups.into_iter().rev() {
            let entry = self.visible[start];
            let popup = self.nodes.get_slot(entry.slot, entry.id);
            let mut scope = popup;
            while let Some(parent) = scope.parent {
                scope = &self.nodes[&parent];
                if scope.anchor_attr.is_some()
                    || scope.clips
                    || scope.style.opacity.is_some()
                    || scope.stacking
                {
                    break;
                }
            }
            let tail = &mut self.visible[start..];
            let len = tail.partition_point(|entry| {
                self.nodes.get_slot(entry.slot, entry.id).index < popup.subtree_end
            });
            let end = len
                + tail[len..]
                    .iter()
                    .take_while(|entry| {
                        let next = self.nodes.get_slot(entry.slot, entry.id);
                        next.index < scope.subtree_end && !next.popup
                    })
                    .count();
            tail[..end].rotate_left(len);
        }
    }
}

impl PaintedNode {
    pub(in crate::app::paint) fn eager_fit(&self) -> bool {
        self.interactive || self.selectable || self.kind == Some(Kind::Input)
    }

    pub(in crate::app::paint) fn fit_label(&mut self, shaper: &mut Shaper, scale: f64) {
        let Some(label) = self.label.realize() else {
            return;
        };
        let content = content_rect_parts(self.rect, &self.style, scale);
        if !label.needs_fit(content, self.wrap) {
            return;
        }
        let _fit = shaper.profile.enter(crate::app::Stage::TextFit);
        // Editable text keeps all its indices even when visually clipped.
        let mut style = self.style.text;
        if self.kind == Some(Kind::Input) && style.wrap == TextWrap::Truncate {
            style.wrap = TextWrap::NoWrap;
        }
        label.fit(shaper, style, scale as f32, content, self.wrap);
        label.offset = text::frame(
            label.visible(),
            content,
            style,
            self.wrap,
            self.multiline,
            None,
        );
        if self.multiline {
            label.restore_scroll(content);
        }
    }

    pub(in crate::app::paint) fn local_transform(&self, scale: f64) -> Affine {
        let style = &self.style;
        let translation = Vec2::new(
            f64::from(style.translate.0) * scale,
            f64::from(style.translate.1) * scale,
        );
        let mut transform = Affine::translate(self.location + translation);
        if style.rotate != 0.0 || style.scale.is_some() {
            let center = self.rect.center().to_vec2();
            transform = transform
                * Affine::translate(center)
                * Affine::rotate(f64::from(style.rotate).to_radians())
                * Affine::scale(f64::from(style.scale.unwrap_or(1.0)))
                * Affine::translate(-center);
        }
        transform
    }
}
