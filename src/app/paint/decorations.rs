use anyrender::{BoxShadowGeometry, BoxShadowKind, PaintScene};
use kurbo::{Affine, BezPath, Join, Rect, RoundedRect, RoundedRectRadii, Shape, Stroke, Vec2};
use peniko::{Color, Fill, Gradient};

use super::{AA, NodeId, PaintedNode, Painter, Resolved, contrast, contrast_ink, positive};
use crate::app::style::Overflow;

pub(super) fn background(
    target: &mut impl PaintScene,
    shape: RoundedRect,
    style: &Resolved,
    transform: Affine,
    scale: f64,
) {
    let opaque = |color: Color| color.components[3] == 1.0;
    let covered = style.gradient.map_or_else(
        || style.bg.is_some_and(opaque),
        |(a, b, _)| opaque(a) && opaque(b),
    );
    let shadows = |target: &mut _, inset| {
        let kind = if inset {
            BoxShadowKind::Inset
        } else {
            BoxShadowKind::Outset
        };
        for layer in style.shadows.iter().filter(|s| s.inset == inset) {
            if layer.blur == 0. {
                let kind = if covered && !inset {
                    BoxShadowKind::OutsetUnclipped
                } else {
                    kind
                };
                crisp_shadow(target, transform, shape, layer, scale, kind);
                continue;
            }
            // Low-alpha UI shadows need only a few coverage levels. Sample
            // the Gaussian edge with nested contours instead of blurring the
            // entire (usually opaque) panel on every CPU frame.
            if covered && layer.blur <= 16. && layer.color.components[3] <= 0.2 {
                soft_edge(target, transform, shape, layer, scale);
                continue;
            }
            PaintScene::draw_box_shadow(
                target,
                transform,
                &shape.into(),
                layer.offset * scale,
                layer.spread * scale,
                layer.blur * scale / 2.,
                layer.color,
                kind,
            );
        }
    };
    shadows(target, false);
    if let Some((from, to, degrees)) = style.gradient {
        let (x, y) = f64::from(degrees).to_radians().sin_cos();
        let half = Vec2::new(x, y) * ((shape.width() * x.abs() + shape.height() * y.abs()) / 2.);
        let fill = Gradient::new_linear(shape.center() - half, shape.center() + half)
            .with_stops([from, to]);
        target.fill(Fill::NonZero, transform, &fill, None, &shape, AA);
    } else if let Some(bg) = style.bg {
        if shape.radii().as_single_radius() == Some(0.) {
            target.fill(Fill::NonZero, transform, bg, None, &shape.rect(), AA);
        } else {
            target.fill(Fill::NonZero, transform, bg, None, &shape, AA);
        }
    }
    shadows(target, true);
}

fn crisp_shadow(
    target: &mut impl PaintScene,
    transform: Affine,
    shape: RoundedRect,
    layer: &crate::app::style::ShadowLayer,
    scale: f64,
    kind: BoxShadowKind,
) {
    let offset = layer.offset * scale;
    if offset.x == 0. && offset.y > 0. && layer.spread == 0. {
        let r = shape.radii();
        let mut edge = shape.rect();
        if layer.inset {
            // Only the top arcs differ. End both contours at the same baseline
            // so even-odd cancels the shared interior.
            let radius = r.top_left.max(r.top_right);
            if offset.y + radius <= shape.height() / 2. {
                edge.y1 = edge.y0 + offset.y + 2. * radius;
                let corners = RoundedRectRadii::new(r.top_left, r.top_right, 0., 0.);
                let mut path = edge.to_rounded_rect(corners).to_path(0.1);
                edge.y0 += offset.y;
                path.extend(edge.to_rounded_rect(corners).path_elements(0.1));
                target.fill(Fill::EvenOdd, transform, layer.color, None, &path, AA);
                return;
            }
        } else if matches!(kind, BoxShadowKind::OutsetUnclipped) {
            // Leave room for a full diameter (kurbo clamps radii) and only
            // square off the top where the opaque background hides it.
            let radius = r.bottom_left.max(r.bottom_right);
            edge.y0 = edge.y1 - 2. * radius;
            edge.y1 += offset.y;
            if edge.y0 >= shape.center().y && offset.y <= shape.height() / 2. {
                let corners = RoundedRectRadii::new(0., 0., r.bottom_right, r.bottom_left);
                target.fill(
                    Fill::NonZero,
                    transform,
                    layer.color,
                    None,
                    &edge.to_rounded_rect(corners),
                    AA,
                );
            } else {
                target.fill(
                    Fill::NonZero,
                    transform,
                    layer.color,
                    None,
                    &(shape + offset),
                    AA,
                );
            }
            return;
        }
    }
    BoxShadowGeometry::new(&shape.into(), offset, layer.spread * scale, 0., kind).draw_unblurred(
        target,
        transform,
        layer.color,
    );
}

fn soft_edge(
    target: &mut impl PaintScene,
    transform: Affine,
    shape: RoundedRect,
    layer: &crate::app::style::ShadowLayer,
    scale: f64,
) {
    let sigma = layer.blur * scale * 0.5;
    let samples: &[(f64, f32)] = if sigma <= 1. {
        &[(-0.8, 0.5), (0.8, 0.5)]
    } else if sigma <= 3. {
        &[(-1.25, 0.25), (0., 0.5), (1.25, 0.25)]
    } else {
        &[
            (-1.8, 0.08),
            (-0.9, 0.24),
            (0., 0.36),
            (0.9, 0.24),
            (1.8, 0.08),
        ]
    };
    if layer.inset {
        target.push_clip_layer(Fill::NonZero, transform, &shape);
    }
    let radii = shape.radii();
    for &(distance, weight) in samples {
        let delta = layer.spread * scale + sigma * distance;
        let d = if layer.inset { -delta } else { delta };
        let rect = shape.rect().inflate(d, d) + layer.offset * scale;
        let radius = |v: f64| (v + d).max(0.);
        let contour = rect.to_rounded_rect(RoundedRectRadii::new(
            radius(radii.top_left),
            radius(radii.top_right),
            radius(radii.bottom_right),
            radius(radii.bottom_left),
        ));
        let ink = layer.color.with_alpha(layer.color.components[3] * weight);
        if layer.inset {
            let mut path = shape.rect().to_path(0.1);
            if positive(rect) {
                path.extend(contour.path_elements(0.1));
            }
            target.fill(Fill::EvenOdd, transform, ink, None, &path, AA);
        } else if positive(rect) {
            // Skip the interior hidden by the opaque background. Inset by
            // the largest corner on each box to keep the hole wholly inside.
            let core = |r: RoundedRect| {
                let a = r.radii();
                let pad = a
                    .top_left
                    .max(a.top_right)
                    .max(a.bottom_left)
                    .max(a.bottom_right)
                    + 1.;
                r.rect().inflate(-pad, -pad)
            };
            let hole = core(shape).intersect(core(contour));
            if positive(hole) {
                let mut path = contour.to_path(0.1);
                path.extend(hole.path_elements(0.1));
                target.fill(Fill::EvenOdd, transform, ink, None, &path, AA);
            } else {
                target.fill(Fill::NonZero, transform, ink, None, &contour, AA);
            }
        }
    }
    if layer.inset {
        target.pop_layer();
    }
}

fn stroke_inset(
    target: &mut impl PaintScene,
    shape: RoundedRect,
    transform: Affine,
    width: f64,
    color: Color,
    inset: f64,
) {
    let d = width / 2. + inset;
    let rect = shape.rect().inflate(-d, -d);
    if !positive(rect) {
        return;
    }
    let r = shape.radii();
    let adjust = |v: f64| if v == 0. { 0. } else { (v - d).max(0.) };
    let radii = RoundedRectRadii::new(
        adjust(r.top_left),
        adjust(r.top_right),
        adjust(r.bottom_right),
        adjust(r.bottom_left),
    );
    let stroke = Stroke::new(width).with_join(Join::Miter);
    if radii.as_single_radius() == Some(0.) {
        target.stroke(&stroke, transform, color, None, &rect, AA);
    } else {
        target.stroke(
            &stroke,
            transform,
            color,
            None,
            &rect.to_rounded_rect(radii),
            AA,
        );
    }
}

pub(super) fn border(
    target: &mut impl PaintScene,
    shape: RoundedRect,
    style: &Resolved,
    transform: Affine,
    scale: f64,
) {
    let widths = style.border_px(scale as f32).map(f64::from);
    let colors = style.border_colors.map(|c| {
        let c = c.unwrap_or(Color::TRANSPARENT);
        if style.high_contrast && contrast(c, style.surface()) < 3. {
            contrast_ink(style.surface())
        } else {
            c
        }
    });
    let [t, r, b, l] = widths;
    if shape.radii().as_single_radius() == Some(0.) {
        let outer = shape.rect();
        let edge = match widths {
            [_, 0., 0., 0.] => Some((
                Rect {
                    y1: outer.y0 + t,
                    ..outer
                },
                colors[0],
            )),
            [0., _, 0., 0.] => Some((
                Rect {
                    x0: outer.x1 - r,
                    ..outer
                },
                colors[1],
            )),
            [0., 0., _, 0.] => Some((
                Rect {
                    y0: outer.y1 - b,
                    ..outer
                },
                colors[2],
            )),
            [0., 0., 0., _] => Some((
                Rect {
                    x1: outer.x0 + l,
                    ..outer
                },
                colors[3],
            )),
            _ => None,
        };
        if let Some((edge, color)) = edge {
            target.fill(
                Fill::NonZero,
                transform,
                color,
                None,
                &edge.intersect(outer),
                AA,
            );
            return;
        }
    }
    // Partition the rounded annulus at the inner corners. Matching colors
    // need just one fill, including a single hairline separator.
    let outer = shape.rect();
    let inner = Rect::new(outer.x0 + l, outer.y0 + t, outer.x1 - r, outer.y1 - b);
    let mut path = shape.to_path(0.1);
    if positive(inner) {
        let a = shape.radii();
        let radii = RoundedRectRadii::new(
            (a.top_left - l.max(t)).max(0.),
            (a.top_right - r.max(t)).max(0.),
            (a.bottom_right - r.max(b)).max(0.),
            (a.bottom_left - l.max(b)).max(0.),
        );
        path.extend(inner.to_rounded_rect(radii).path_elements(0.1));
    }
    let Some(first) = widths.iter().position(|w| *w > 0.) else {
        return;
    };
    if (0..4).all(|i| widths[i] == 0. || colors[i] == colors[first]) {
        target.fill(Fill::EvenOdd, transform, colors[first], None, &path, AA);
        return;
    }
    let corners = |q: Rect| [(q.x0, q.y0), (q.x1, q.y0), (q.x1, q.y1), (q.x0, q.y1)];
    let outside = corners(outer);
    // Extend each sector past the corner arc; stopping at the rectangular
    // inner box would leave holes around the inner rounded corners.
    let center = if positive(inner) {
        inner.center()
    } else {
        outer.center()
    };
    let inside = corners(if positive(inner) {
        inner
    } else {
        Rect::from_center_size(center, (0., 0.))
    });
    for i in 0..4 {
        if widths[i] == 0. {
            continue;
        }
        let j = (i + 1) % 4;
        let mut wedge = BezPath::new();
        wedge.move_to(outside[i]);
        wedge.line_to(outside[j]);
        wedge.line_to(inside[j]);
        wedge.line_to(center);
        wedge.line_to(inside[i]);
        wedge.close_path();
        target.push_clip_layer(Fill::NonZero, transform, &wedge);
        target.fill(Fill::EvenOdd, transform, colors[i], None, &path, AA);
        target.pop_layer();
    }
}

impl PaintedNode {
    fn has_scrollbars(&self) -> bool {
        self.style.overflow == Overflow::Scroll && self.scroll_min != self.scroll_max
    }
}

impl Painter {
    // The nearest scrolling clip determines the entire chain of highlighted
    // thumbs. Moving between siblings in the same pane needs no redraw.
    pub(in crate::app) fn scrollbar_owner(&self, id: Option<NodeId>) -> Option<NodeId> {
        let mut id = id?;
        loop {
            let item = self.nodes.get(&id)?;
            if item.has_scrollbars() {
                return Some(id);
            }
            id = item.clip_parent?;
        }
    }

    // Scrollbars belong inside the child clip, rings outside it. Both are
    // composited with the node, before popping its opacity layer.
    pub(super) fn finish_node(&self, id: NodeId, target: &mut impl PaintScene, scale: f64) {
        let item = &self.nodes[&id];
        let style = &item.style;
        if item.clips && !item.children.is_empty() {
            if item.has_scrollbars() {
                let hover = self
                    .interaction
                    .hovered
                    .and_then(|id| self.nodes.get(&id))
                    .is_some_and(|h| (item.index..item.subtree_end).contains(&h.index));
                scrollbars(item, target, scale, hover);
            }
            target.pop_layer();
        }
        let shape = item.rect.to_rounded_rect(style.radii(scale));
        if let Some(ring) = style.ring {
            let inset = if ring.inset {
                0.
            } else {
                -(ring.width + ring.offset) * scale
            };
            stroke_inset(
                target,
                shape,
                item.transform,
                ring.width * scale,
                ring.color,
                inset,
            );
        }
        if self.interaction.focus_visible
            && self.interaction.focused == Some(id)
            && !item.blocked
            && (!style.focus_rule || style.high_contrast)
        {
            let accent = style.palette.color("focus_ring").unwrap();
            let threshold = if style.high_contrast { 7. } else { 3. };
            let color = if contrast(accent, style.surface()) >= threshold {
                accent
            } else {
                contrast_ink(style.surface())
            };
            let width = if style.high_contrast { 3. } else { 2. };
            stroke_inset(target, shape, item.transform, width * scale, color, scale);
        }
        if style.opacity.is_some() {
            target.pop_layer();
        }
    }
}

fn scrollbars(item: &PaintedNode, target: &mut impl PaintScene, scale: f64, hover: bool) {
    let range = item.scroll_max - item.scroll_min;
    let pos = item.scroll - item.scroll_min;
    let color = contrast_ink(item.style.surface()).with_alpha(if hover { 0.42 } else { 0.23 });
    let pad = (3. * scale).round();
    let thickness = (4. * scale).round().max(1.);
    let (w, h) = (item.rect.width(), item.rect.height());
    for (vertical, extent, cross, offset, travel, other) in [
        (true, h, w, pos.y, range.y, range.x),
        (false, w, h, pos.x, range.x, range.y),
    ] {
        let track = extent - 2. * pad - if other > 0. { thickness + pad } else { 0. };
        if travel <= 0. || track <= thickness || cross < thickness + pad {
            continue;
        }
        let length = (track * extent / (extent + travel))
            .max(18. * scale)
            .min(track)
            .round();
        let start = pad + ((track - length) * offset / travel).round();
        let edge = cross - pad;
        let rect = if vertical {
            Rect::new(edge - thickness, start, edge, start + length)
        } else {
            Rect::new(start, edge - thickness, start + length, edge)
        };
        target.fill(
            Fill::NonZero,
            item.transform,
            color,
            None,
            &rect.to_rounded_rect(thickness / 2.),
            AA,
        );
    }
}
