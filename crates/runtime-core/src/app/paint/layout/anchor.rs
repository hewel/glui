use std::collections::HashMap;

use kurbo::{Affine, Rect, Vec2};

use super::{NodeId, Painter, Scene, positive};
use crate::app::events::{Align, Anchor, AnchorWidth, Placement, Side};
use crate::app::paint::{NodeRef, list::MotionHint};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum AnchorFailure {
    Missing,
    Duplicate,
    Blocked,
    Cycle,
}

#[derive(Debug, PartialEq, Eq)]
pub struct AnchorDiagnostic {
    pub node: NodeId,
    pub failure: AnchorFailure,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OverlayLayer {
    Overlay,
    Tooltip,
}

struct Overlay {
    id: NodeId,
    target: Result<NodeId, AnchorFailure>,
    placement: Placement,
    layer: OverlayLayer,
    backdrop: bool,
    parent: Option<usize>,
    hidden: bool,
    anchor_origin: Option<Vec2>,
}

#[derive(Default)]
pub(in crate::app::paint) struct Anchors {
    overlays: Vec<Overlay>,
    // Nearest overlay (including self), indexed by scene preorder.
    owner: Vec<Option<usize>>,
    order: Vec<usize>,
    tooltips: Vec<NodeRef>,
    diagnostics: Vec<AnchorDiagnostic>,
}

impl Anchors {
    pub(super) fn is_empty(&self) -> bool {
        self.overlays.is_empty()
    }
}

impl Painter {
    pub fn is_overlay_hidden(&self, id: NodeId) -> bool {
        !self.anchors.overlays.is_empty()
            && self
                .nodes
                .get(&id)
                .and_then(|node| self.anchors.owner.get(node.index).copied().flatten())
                .is_some_and(|i| self.anchors.overlays[i].hidden)
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn anchor_diagnostics(&self) -> &[AnchorDiagnostic] {
        &self.anchors.diagnostics
    }

    // Resolve names and dependencies only when the scene changes. A wheel
    // event needs neither a scene scan nor a new string index.
    pub(super) fn resolve_anchors(&mut self, scene: &Scene) {
        use AnchorFailure::*;
        let plan = &mut self.anchors;
        plan.overlays.clear();
        plan.owner.clear();
        plan.order.clear();
        plan.diagnostics.clear();
        if !scene.has_anchors {
            return;
        }

        let mut names = HashMap::new();
        for node in &scene.nodes {
            if node.attrs.id.is_empty() {
                continue;
            }
            let entry = names.entry(node.attrs.id.as_str()).or_insert(Err(Blocked));
            if !self.nodes[&node.id].blocked {
                *entry = if *entry == Err(Blocked) {
                    Ok(node.id)
                } else {
                    Err(Duplicate)
                };
            }
        }
        for node in &scene.nodes {
            let parent = node.parent.and_then(|i| plan.owner[i]);
            let Some((anchor, placement)) = &node.attrs.anchor else {
                plan.owner.push(parent);
                continue;
            };
            let item = &self.nodes[&node.id];
            let target = match anchor {
                Anchor::Parent => item.parent.ok_or(Missing),
                Anchor::Id(name) => names.get(name.as_str()).copied().unwrap_or(Err(Missing)),
            }
            .and_then(|id| {
                let target = &self.nodes[&id];
                if item.blocked || target.blocked {
                    Err(Blocked)
                } else if (item.index..item.subtree_end).contains(&target.index) {
                    Err(Cycle)
                } else {
                    Ok(id)
                }
            });
            plan.owner.push(Some(plan.overlays.len()));
            plan.overlays.push(Overlay {
                id: node.id,
                target,
                placement: *placement,
                layer: if node.attrs.role == "tooltip" {
                    OverlayLayer::Tooltip
                } else {
                    OverlayLayer::Overlay
                },
                backdrop: node.attrs.anchor_backdrop,
                parent,
                hidden: true,
                anchor_origin: None,
            });
        }

        // Iterative postorder: a named chain can be much deeper than the UI
        // tree. Both the enclosing overlay and the target's overlay must be
        // resolved before this one, even for forward references.
        let mut done = vec![false; plan.overlays.len()];
        let mut active = vec![None; plan.overlays.len()];
        let mut path = Vec::new();
        for root in 0..plan.overlays.len() {
            if done[root] {
                continue;
            }
            path.push(root);
            while let Some(&i) = path.last() {
                active[i] = Some(path.len() - 1);
                let overlay = &plan.overlays[i];
                let target = overlay
                    .target
                    .ok()
                    .and_then(|id| plan.owner[self.nodes[&id].index]);
                if overlay.target.is_ok()
                    && let Some(next) = [overlay.parent, target]
                        .into_iter()
                        .flatten()
                        .find(|&j| !done[j])
                {
                    if let Some(start) = active[next] {
                        for &j in &path[start..] {
                            plan.overlays[j].target = Err(Cycle);
                        }
                    } else {
                        path.push(next);
                    }
                    continue;
                }
                path.pop();
                done[i] = true;
                plan.order.push(i);
            }
        }
        for overlay in &plan.overlays {
            if let Err(failure) = overlay.target {
                plan.diagnostics.push(AnchorDiagnostic {
                    node: overlay.id,
                    failure,
                });
            }
        }
    }

    pub(super) fn constrain_overlays(
        &mut self,
        scene: &Scene,
        viewport: taffy::Size<f32>,
        scale: f64,
    ) {
        use taffy::prelude::length;

        // Independent overlays share a solve. Flush pending widths before
        // reading a trigger inside a reflowing overlay, even for forward IDs.
        let mut pending = false;
        for index in 0..self.anchors.order.len() {
            let i = self.anchors.order[index];
            let overlay = &self.anchors.overlays[i];
            if overlay.backdrop {
                continue;
            }
            let id = overlay.id;
            let target = overlay.target.ok();
            let view = overlay.placement.viewport(self.bounds, scale);
            let slot = self.nodes.slot(&id).unwrap();
            let policy = self.nodes[slot].anchor_attr.as_ref().unwrap().width;
            if pending
                && policy != AnchorWidth::Intrinsic
                && (overlay.parent.is_some()
                    || target.is_some_and(|id| self.anchors.owner[self.nodes[&id].index].is_some()))
            {
                self.measure_overlays(scene, viewport, scale);
                pending = false;
            }
            let _style = self.profile().enter(crate::app::Stage::Style);
            let size = self.nodes[slot].solver.final_layout.size;
            let width = view.width().floor() as f32;
            let height = view.height().floor() as f32;
            let trigger = target.map(|id| self.nodes[&id].solver.final_layout.size.width);
            let desired = match (policy, trigger) {
                (AnchorWidth::Match, Some(w)) => w,
                (AnchorWidth::AtLeast, Some(w)) => w.max(size.width),
                _ => size.width,
            }
            .min(width);
            let item = &mut self.nodes[slot];
            // Available height is applied to the reflowed scrollport, not
            // to this measurement: flipping needs its full authored height.
            let state = item.anchor_attr.as_mut().unwrap();
            let available = state.max_available_height;
            if size.width == desired && (available || size.height <= height) {
                continue;
            }
            let style = std::rc::Rc::make_mut(&mut item.flex);
            if size.width != desired {
                style.max_size.width = length(desired);
                style.min_size.width = length(if policy == AnchorWidth::Intrinsic {
                    0.
                } else {
                    desired
                });
            }
            if !available
                && (size.height > height
                    || item.style.max_height == crate::app::style::Dimension::Auto)
            {
                style.max_size.height = length(height);
                if size.height > height {
                    style.min_size.height = length(0.);
                }
            }
            state.constrained = true;
            self.nodes.mark_dirty_slot(slot, scene, &self.order_slots);
            self.shaper.profile.count(|c| c.styles_written += 1);
            self.constrained.push(id);
            pending = true;
        }
        if pending {
            self.measure_overlays(scene, viewport, scale);
        }
    }

    fn measure_overlays(&mut self, scene: &Scene, viewport: taffy::Size<f32>, scale: f64) {
        self.profile().count(|c| c.anchor_second_passes += 1);
        self.measure_tree(scene, viewport, scale as f32, None);
    }

    fn apply_overlay_height(&mut self, scene: Option<&Scene>, id: NodeId, height: f32, scale: f64) {
        use taffy::prelude::length;
        let slot = self.nodes.slot(&id).unwrap();
        let item = &mut self.nodes[slot];
        let measured = item.solver.final_layout.size.height;
        if measured != height
            && let Some(scene) = scene
        {
            let state = item.anchor_attr.as_mut().unwrap();
            state.natural_height.get_or_insert(measured);
            if !state.constrained {
                state.constrained = true;
                self.constrained.push(id);
            }
            let style = std::rc::Rc::make_mut(&mut item.flex);
            style.max_size.height = length(height);
            style.min_size.height = length(0.);
            let range = item.index..item.subtree_end;
            self.nodes.mark_dirty_slot(slot, scene, &self.order_slots);
            self.shaper.profile.count(|c| c.styles_written += 1);
            let viewport = taffy::Size {
                width: self.bounds.width() as f32,
                height: self.bounds.height() as f32,
            };
            self.measure_overlays(scene, viewport, scale);
            for index in range.rev() {
                let slot = self.order_slots[index];
                let parent_box = self.nodes[slot].parent.map(|parent| {
                    let p = &self.nodes[&parent];
                    (p.solver.unrounded_layout.size, p.solver.final_layout.size)
                });
                let has_text = !scene.nodes[index].text.is_empty();
                let item = &mut self.nodes[slot];
                item.sync_geometry(false, self.bounds, scale, has_text, parent_box);
                if item.eager_fit() {
                    item.fit_label(&mut self.shaper, scale);
                }
                self.refresh_bounds(&self.nodes[slot]);
            }
            self.editor_dirty = true;
        } else if item.rect.height() != f64::from(height) {
            // Scrolling has no Scene. Project the new hit/clip box immediately;
            // prepare finishes descendant layout before the next paint.
            item.rect.y1 = f64::from(height);
            *item.fragment.get_mut() = None;
            self.refresh_bounds(&self.nodes[slot]);
        }
        let item = &mut self.nodes[slot];
        self.anchor_reflow |= scene.is_none() && measured != height;
        if item.scroll_enabled {
            let layout = &item.solver.final_layout;
            let extent = super::scroll_extent(
                layout.scroll_height(),
                item.solver.unrounded_layout.scroll_height(),
            );
            let overflow = (extent + f64::from(layout.size.height - height)).max(0.);
            if layout.scrollable_overflow_rect.is_reversed().y {
                item.scroll_min.y = -overflow;
            } else {
                item.scroll_max.y = overflow;
            }
            item.clamp_scroll();
        }
    }

    // Project the solved edge through the intervening containers, but not
    // through the requesting card's own presentation transform.
    pub(super) fn anchor_origin(&self, item: &super::PaintedNode, scale: f64) -> Option<Vec2> {
        let owner = (*self.anchors.owner.get(item.index)?)?;
        let overlay = &self.anchors.overlays[owner];
        if self.order[item.index] == overlay.id {
            return overlay.anchor_origin;
        }
        let parent = &self.nodes[&item.parent?];
        let pivot = self.anchor_origin(parent, scale)?;
        let point = if parent.anchor_attr.is_some() {
            pivot
        } else {
            let transform =
                Self::compose_transform(parent, self.presented(parent), scale, Some(pivot));
            let inverse = super::try_inverse(transform)?;
            (inverse * (pivot + parent.location).to_point()).to_vec2()
        };
        Some(point + parent.scroll - item.location)
    }

    pub(super) fn position_overlays(&mut self, scene: Option<&Scene>, scale: f64) {
        for index in 0..self.anchors.order.len() {
            let i = self.anchors.order[index];
            let overlay = &self.anchors.overlays[i];
            let Ok(target) = overlay.target else { continue };
            let anchor = &self.nodes[&target];
            let hidden = overlay
                .parent
                .is_some_and(|j| self.anchors.overlays[j].hidden)
                || !positive(anchor.clip)
                || !positive(anchor.visual_rect.intersect(anchor.clip));
            let id = overlay.id;
            let placement = overlay.placement;
            let tooltip = overlay.layer == OverlayLayer::Tooltip;
            let backdrop = overlay.backdrop;
            self.anchors.overlays[i].hidden = hidden;
            if hidden {
                continue;
            }
            let item = &self.nodes[&id];
            let rtl = item.style.rtl || anchor.style.rtl;
            let trigger = anchor.visual_rect;
            // The presentation transform must not feed back into flip, shift,
            // height constraints, or the offset that places the popup.
            let mut bounds =
                Self::authored_transform(item, scale, None).transform_rect_bbox(item.rect);
            let (side, origin) = if backdrop {
                (placement.side, Vec2::ZERO)
            } else if item.anchor_attr.as_ref().unwrap().max_available_height {
                // Never feed the previous scroll position's cap back into flip selection.
                let natural = f64::from(
                    item.anchor_attr
                        .as_ref()
                        .unwrap()
                        .natural_height
                        .unwrap_or(item.solver.final_layout.size.height),
                );
                let full = Rect {
                    y1: natural,
                    ..item.rect
                };
                let popup = Self::authored_transform(item, scale, None).transform_rect_bbox(full);
                let (side, pos) = placement.solve(trigger, popup, self.bounds, scale, rtl);
                let view = placement.viewport(self.bounds, scale);
                let gap = f64::from(placement.gap) * scale;
                let available = match side {
                    Side::Top => trigger.y0 - view.y0 - gap,
                    Side::Bottom => view.y1 - trigger.y1 - gap,
                    Side::Left | Side::Right => view.height(),
                }
                .max(0.)
                .floor();
                let height = natural.min(available);
                self.apply_overlay_height(scene, id, height as f32, scale);
                let item = &self.nodes[&id];
                bounds = Self::authored_transform(item, scale, None).transform_rect_bbox(item.rect);
                if bounds.size() == popup.size() {
                    (side, pos)
                } else {
                    Placement {
                        side,
                        flip: false,
                        ..placement
                    }
                    .solve(trigger, bounds, self.bounds, scale, rtl)
                }
            } else {
                placement.solve(trigger, bounds, self.bounds, scale, rtl)
            };
            let item = &self.nodes[&id];
            let anchor_origin = (!backdrop).then(|| {
                let center = trigger.center().to_vec2() - origin;
                let w = item.rect.width();
                let h = item.rect.height();
                match side {
                    Side::Bottom => Vec2::new(center.x.clamp(0., w), 0.),
                    Side::Top => Vec2::new(center.x.clamp(0., w), h),
                    Side::Right => Vec2::new(0., center.y.clamp(0., h)),
                    Side::Left => Vec2::new(w, center.y.clamp(0., h)),
                }
            });
            let range = item.index..item.subtree_end;
            if self.anchors.overlays[i].anchor_origin != anchor_origin {
                self.anchors.overlays[i].anchor_origin = anchor_origin;
                // Culling uses cached parent-space bounds before world projection.
                for index in range.clone().rev() {
                    if self.anchors.owner[index] == Some(i) {
                        self.refresh_bounds(&self.nodes[self.order_slots[index]]);
                    }
                }
            }
            if item.style.origin() == glui_bytecode::OriginSpec::Anchor {
                bounds = Self::authored_transform(item, scale, anchor_origin)
                    .transform_rect_bbox(item.rect);
            }
            let base = Affine::translate(origin - bounds.origin().to_vec2());
            // A named target may itself live in a tooltip. Resolve in dependency
            // order, but defer the complete tooltip runs until after all overlays.
            if tooltip {
                std::mem::swap(&mut self.visible, &mut self.anchors.tooltips);
            }
            // Portal placement replaces the logical parent's transform.
            self.collect_visible(range, base, scale, MotionHint::Static);
            if tooltip {
                std::mem::swap(&mut self.visible, &mut self.anchors.tooltips);
            }
        }
        self.visible.append(&mut self.anchors.tooltips);
    }
}

impl Placement {
    pub(super) fn viewport(self, viewport: Rect, scale: f64) -> Rect {
        let padding = f64::from(self.padding) * scale;
        viewport.inflate(
            -padding.min(viewport.width() / 2.),
            -padding.min(viewport.height() / 2.),
        )
    }

    fn solve(
        self,
        anchor: Rect,
        popup: Rect,
        viewport: Rect,
        scale: f64,
        rtl: bool,
    ) -> (Side, Vec2) {
        use Side::*;
        let view = self.viewport(viewport, scale);
        let gap = f64::from(self.gap) * scale;
        let (w, h) = (popup.width(), popup.height());
        let sides = match self.side {
            Top => [Top, Bottom, Right, Left],
            Bottom => [Bottom, Top, Right, Left],
            Right => [Right, Left, Bottom, Top],
            Left => [Left, Right, Bottom, Top],
        };
        let cross = |start: f64, end: f64, size: f64, min: f64, max: f64, reverse: bool| {
            let pos = match self.align {
                Align::Center => (start + end - size) / 2.,
                align if (align == Align::Start) != reverse => start,
                _ => end - size,
            };
            if self.shift {
                pos.clamp(min, (max - size).max(min))
            } else {
                pos
            }
        };
        let mut best = (self.side, Vec2::ZERO);
        let mut area = -1.;
        for side in sides {
            let (pos, fits) = match side {
                Top | Bottom => {
                    let x = cross(anchor.x0, anchor.x1, w, view.x0, view.x1, rtl);
                    let y = if side == Top {
                        anchor.y0 - gap - h
                    } else {
                        anchor.y1 + gap
                    };
                    (Vec2::new(x, y), y >= view.y0 && y + h <= view.y1)
                }
                Left | Right => {
                    let x = if side == Left {
                        anchor.x0 - gap - w
                    } else {
                        anchor.x1 + gap
                    };
                    let y = cross(anchor.y0, anchor.y1, h, view.y0, view.y1, false);
                    (Vec2::new(x, y), x >= view.x0 && x + w <= view.x1)
                }
            };
            if fits || !self.flip {
                return (side, pos.round());
            }
            let visible = Rect::from_origin_size(pos.to_point(), popup.size()).intersect(view);
            let score = visible.width() * visible.height();
            if score > area {
                area = score;
                best = (side, pos.round());
            }
        }
        best
    }
}
