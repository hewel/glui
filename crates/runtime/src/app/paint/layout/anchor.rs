use std::collections::HashMap;

use kurbo::{Affine, Rect, Vec2};

use super::{NodeId, Painter, Scene, positive};
use crate::app::events::{Align, Anchor, Placement, Side};
use crate::app::paint::NodeRef;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(in crate::app) enum AnchorFailure {
    Missing,
    Duplicate,
    Blocked,
    Cycle,
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::app) struct AnchorDiagnostic {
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
    pub(in crate::app) fn is_overlay_hidden(&self, id: NodeId) -> bool {
        !self.anchors.overlays.is_empty()
            && self
                .nodes
                .get(&id)
                .and_then(|node| self.anchors.owner.get(node.index).copied().flatten())
                .is_some_and(|i| self.anchors.overlays[i].hidden)
    }

    #[cfg(test)]
    pub(in crate::app) fn anchor_diagnostics(&self) -> &[AnchorDiagnostic] {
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

    pub(super) fn constrain_overlays(&mut self, scene: &Scene, scale: f64) -> bool {
        use taffy::prelude::length;
        let _style = self.profile().enter(crate::app::Stage::Style);
        for overlay in &self.anchors.overlays {
            if overlay.backdrop {
                continue;
            }
            let slot = self.nodes.slot(&overlay.id).unwrap();
            let item = &mut self.nodes[slot];
            let size = item.solver.final_layout.size;
            let view = overlay.placement.viewport(self.bounds, scale);
            let width = view.width().floor() as f32;
            let height = view.height().floor() as f32;
            if size.width <= width && size.height <= height {
                continue;
            }
            let style = std::rc::Rc::make_mut(&mut item.flex);
            if size.width > width {
                style.max_size.width = length(width);
                style.min_size.width = length(0.);
            }
            // Narrowing can introduce wrapping in the second (final) pass.
            if size.height > height || item.style.max_height == crate::app::style::Dimension::Auto {
                style.max_size.height = length(height);
                if size.height > height {
                    style.min_size.height = length(0.);
                }
            }
            self.nodes.mark_dirty_slot(slot, scene, &self.order_slots);
            self.shaper.profile.count(|c| c.styles_written += 1);
            self.constrained.push(overlay.id);
        }
        !self.constrained.is_empty()
    }

    pub(super) fn position_overlays(&mut self, scale: f64) {
        for index in 0..self.anchors.order.len() {
            let i = self.anchors.order[index];
            let overlay = &self.anchors.overlays[i];
            let Ok(target) = overlay.target else { continue };
            let anchor = &self.nodes[&target];
            let hidden = overlay
                .parent
                .is_some_and(|j| self.anchors.overlays[j].hidden)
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
            let local = item.local_transform(scale);
            let bounds = local.transform_rect_bbox(item.rect);
            let origin = if backdrop {
                Vec2::ZERO
            } else {
                placement.solve(
                    anchor.visual_rect,
                    bounds,
                    self.bounds,
                    scale,
                    item.style.rtl || anchor.style.rtl,
                )
            };
            let base = Affine::translate(origin - bounds.origin().to_vec2());
            let range = item.index..item.subtree_end;
            // A named target may itself live in a tooltip. Resolve in dependency
            // order, but defer the complete tooltip runs until after all overlays.
            if tooltip {
                std::mem::swap(&mut self.visible, &mut self.anchors.tooltips);
            }
            self.collect_visible(range, base, scale);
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

    fn solve(self, anchor: Rect, popup: Rect, viewport: Rect, scale: f64, rtl: bool) -> Vec2 {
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
        let mut best = Vec2::ZERO;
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
                return pos.round();
            }
            let visible = Rect::from_origin_size(pos.to_point(), popup.size()).intersect(view);
            let score = visible.width() * visible.height();
            if score > area {
                area = score;
                best = pos;
            }
        }
        best.round()
    }
}
