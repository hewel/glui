use kurbo::{Affine, Point, Rect, Vec2};

use super::{Kind, NodeId, PaintedNode, Painter, Resolved, Scene, TextWrap};
use crate::app::paint::{NodeRef, Shaper, list::MotionHint, text};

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

pub(in crate::app::paint) fn try_inverse(transform: Affine) -> Option<Affine> {
    let det = transform.determinant();
    if det == 0. || !det.is_finite() {
        return None;
    }
    let inverse = transform.inverse();
    inverse.is_finite().then_some(inverse)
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
    pub(in crate::app::paint) fn motion_clip(&self, item: &PaintedNode) -> Option<Rect> {
        use glui_bytecode::RevealAxisSpec::*;
        let motion = item.style.motion.as_ref()?;
        let rect = item.rect;
        if motion.reveal.is_some()
            && let Some((axis, fraction)) = self.presented(item).overrides.and_then(|p| p.reveal)
            && fraction < 1.
        {
            let f = f64::from(fraction);
            let (w, h) = (rect.width(), rect.height());
            return Some(match axis {
                Vertical => Rect::new(0., 0., w, h * f),
                Horizontal if item.style.rtl => Rect::new(w * (1. - f), 0., w, h),
                Horizontal => Rect::new(0., 0., w * f, h),
            });
        }
        self.animations
            .collapse_height(self.order[item.index], &item.style)
            .map(|_| rect)
    }

    pub(in crate::app::paint) fn apply_presentation(&mut self) {
        if self.animations.dirty.is_empty() {
            return;
        }
        let mut paints = 0;
        let mut transforms = 0;
        for (id, dirty) in self.animations.dirty.drain() {
            let item = self.nodes.get_mut(&id).unwrap();
            if dirty.paint {
                *item.fragment.get_mut() = None;
                paints += 1;
            }
            if dirty.geometry {
                transforms += 1;
                self.bounds_updates.push(item.index);
                let mut parent = item.parent;
                while let Some(id) = parent {
                    let ancestor = &self.nodes[&id];
                    if ancestor.clips {
                        break;
                    }
                    self.bounds_updates.push(ancestor.index);
                    parent = ancestor.parent;
                }
            }
        }
        self.profile().count(|c| {
            c.presentation_paint_updates += paints;
            c.presentation_geometry_updates += transforms;
        });
        if transforms == 0 {
            return;
        }
        // Reverse preorder visits shared ancestors once, after all changed children.
        self.bounds_updates.sort_unstable();
        self.bounds_updates.dedup();
        while let Some(index) = self.bounds_updates.pop() {
            self.refresh_bounds(&self.nodes[self.order_slots[index]]);
        }
        // Project constrained overlays without scheduling a solver pass for a
        // presentation-only change. Scroll-driven reflows remain independent.
        let reflow = self.anchor_reflow;
        self.update_visible(None);
        self.anchor_reflow = reflow;
    }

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
        let bounds = self
            .local_transform(item, scale)
            .transform_rect_bbox(bounds);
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
        let mut transform = self.local_transform(item, self.viewport.unwrap().1);
        let mut parent = item.parent;
        while let Some(id) = parent {
            let ancestor = &self.nodes[&id];
            transform = Affine::translate(-ancestor.scroll) * transform;
            if positive(ancestor.clip) {
                return ancestor.transform * transform;
            }
            transform = self.local_transform(ancestor, self.viewport.unwrap().1) * transform;
            parent = ancestor.parent;
        }
        transform
    }

    // Detached modals and drag previews can start below a culled branch.
    // Stop at the first projected ancestor, just as for world_transform.
    pub(in crate::app::paint) fn projected_motion(&self, item: &PaintedNode) -> MotionHint {
        let mut item = item;
        if !self.animations.has_active_transform() {
            return MotionHint::Static;
        }
        let mut motion = MotionHint::Static;
        while !positive(item.clip) {
            motion = motion.max(self.animations.local_motion(self.order[item.index]));
            if motion == MotionHint::GeneralTransform || item.anchor_attr.is_some() {
                return motion;
            }
            let Some(parent) = item.parent else {
                return motion;
            };
            item = &self.nodes[&parent];
        }
        motion.max(item.motion_hint)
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
        self.collect_visible(
            0..self.order.len(),
            Affine::IDENTITY,
            scale,
            MotionHint::Static,
        );
        // Outside anchors are blocked by resolve_anchors. Collect the active
        // modal after all base content, including legacy absolute popups.
        if let Some(start) = self.modal.filter(|&i| i != 0) {
            let modal = self
                .nodes
                .get_slot(self.order_slots[start], self.order[start]);
            if modal.anchor_attr.is_none() {
                let parent = &self.nodes[&modal.parent.unwrap()];
                let base = self.world_transform(parent) * Affine::translate(-parent.scroll);
                let motion = self.projected_motion(parent);
                self.collect_visible(start..modal.subtree_end, base, scale, motion);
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
        parent_motion: MotionHint,
    ) {
        let mut popups = Vec::new();
        let mut index = range.start;
        let mut cached_parent = None;
        let mut inherited = (Affine::IDENTITY, self.bounds, None, MotionHint::Static);
        let moving = self.animations.has_active_transform();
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
            let (base, clip, clip_parent, motion) = if index == range.start {
                (base, self.bounds, None, parent_motion)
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
                                parent.motion_hint,
                            )
                        } else {
                            let chain = if self.motion_clip(parent).is_some() {
                                cached_parent
                            } else {
                                parent.clip_parent
                            };
                            (base, parent.clip, chain, parent.motion_hint)
                        }
                    } else {
                        (Affine::IDENTITY, self.bounds, None, MotionHint::Static)
                    };
                }
                inherited
            };
            if !positive(clip)
                || !positive(
                    base.transform_rect_bbox(current.subtree_bounds.get())
                        .intersect(clip),
                )
            {
                index = current.subtree_end;
                continue;
            }
            let transform = base * self.local_transform(current, scale);
            let mut clip = clip;
            if let Some(local) = self.motion_clip(current) {
                clip = clip.intersect(transform.transform_rect_bbox(local));
                if !positive(local) || !positive(clip) {
                    index = current.subtree_end;
                    continue;
                }
            }
            let Some(inverse) = try_inverse(transform) else {
                index = current.subtree_end;
                continue;
            };
            index += 1;
            if current.popup && current.anchor_attr.is_none() {
                popups.push(self.visible.len());
            }
            self.visible.push(NodeRef { id, slot });
            let item = self.nodes.get_slot_mut(slot, id);
            item.transform = transform;
            item.motion_hint = if moving && motion != MotionHint::GeneralTransform {
                motion.max(self.animations.local_motion(id))
            } else {
                motion
            };
            item.inverse = inverse;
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
                    || self.motion_clip(scope).is_some()
                    || self.presented(scope).opacity().is_some()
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
}

impl Painter {
    pub(in crate::app::paint) fn local_transform(&self, item: &PaintedNode, scale: f64) -> Affine {
        let presented = self.presented(item);
        let anchor = if item.style.origin() == glui_bytecode::OriginSpec::Anchor {
            self.anchor_origin(item, scale)
        } else {
            None
        };
        Self::compose_transform(item, presented, scale, anchor)
    }

    pub(super) fn authored_transform(
        item: &PaintedNode,
        scale: f64,
        anchor: Option<Vec2>,
    ) -> Affine {
        Self::compose_transform(
            item,
            crate::app::animation::Presented {
                style: &item.style,
                overrides: None,
                clip: None,
            },
            scale,
            anchor,
        )
    }

    pub(super) fn compose_transform(
        item: &PaintedNode,
        presented: crate::app::animation::Presented<'_>,
        scale: f64,
        anchor: Option<Vec2>,
    ) -> Affine {
        use glui_bytecode::OriginSpec;
        let (ax, ay) = presented.translate();
        let (fx, fy) = presented.flip();
        let (pct_x, pct_y) = presented.translate_percent();
        // Layout already scaled the rect; only logical pixel offsets need scaling.
        let translation = Vec2::new(
            f64::from(ax + fx) * scale + item.rect.width() * f64::from(pct_x) / 100.,
            f64::from(ay + fy) * scale + item.rect.height() * f64::from(pct_y) / 100.,
        );
        let mut transform = Affine::translate(item.location + translation);
        let rotate = presented.rotate();
        let zoom = presented.scale().unwrap_or(1.);
        if rotate != 0.0 || zoom != 1. {
            let center = match item.style.origin() {
                OriginSpec::Percent(x, y) => Vec2::new(
                    item.rect.width() * f64::from(x) / 100.,
                    item.rect.height() * f64::from(y) / 100.,
                ),
                OriginSpec::Px(x, y) => Vec2::new(f64::from(x) * scale, f64::from(y) * scale),
                OriginSpec::Anchor => anchor.unwrap_or_else(|| item.rect.center().to_vec2()),
            };
            transform = transform
                * Affine::translate(center)
                * Affine::rotate(f64::from(rotate).to_radians())
                * Affine::scale(f64::from(zoom))
                * Affine::translate(-center);
        }
        transform
    }
}
