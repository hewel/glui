use super::{BoxShape, Presented};
use anyrender::{BoxShadowGeometry, BoxShadowKind, PaintScene};
use kurbo::{Affine, BezPath, Join, Rect, RoundedRectRadii, Shape, Stroke, Vec2};
use peniko::{Color, Fill, Gradient};

use super::list::{Border, Target};
use super::{AA, NodeId, PaintedNode, Painter, Resolved, contrast, contrast_ink, positive};
use crate::app::style::{Overflow, ShadowLayer};

impl Border {
    fn resolve_sides(
        shape: BoxShape,
        widths: [f32; 4],
        colors: [Option<Color>; 4],
        style: &Resolved,
    ) -> Self {
        let widths = widths.map(f64::from);
        let colors = colors.map(|c| {
            let c = c.unwrap_or(Color::TRANSPARENT);
            if style.high_contrast && contrast(c, style.surface()) < 3. {
                contrast_ink(style.surface())
            } else {
                c
            }
        });
        Self {
            shape,
            widths,
            colors,
        }
    }

    fn resolve_inner(shape: BoxShape, presented: Presented<'_>, scale: f64) -> Self {
        Self::resolve_sides(
            shape,
            presented.style.inner_border_px(scale as f32),
            presented.inner_border_colors(),
            presented.style,
        )
    }

    fn fill_shape(&self) -> Option<BoxShape> {
        // Split AA overlap between the two edges of a hairline. Beyond one
        // pixel, moving the fill further mostly changes the gradient span.
        let mut inset = std::array::from_fn(|i| {
            let w = self.widths[i];
            if w > 0. && self.colors[i].components[3] == 1. {
                (w * 0.5).min(1.)
            } else {
                0.
            }
        });
        if !self.shape.is_rect() {
            // Unequal offsets change corner centers and continuous shoulders.
            // Never pull the fill away from an unbordered or translucent sector.
            inset = [inset.into_iter().fold(1., f64::min); 4];
        }
        if inset == [0.; 4] {
            return Some(self.shape);
        }
        self.shape.border_inner(inset)
    }
}

pub(super) fn paint_box(
    target: &mut impl Target,
    shape: BoxShape,
    presented: Presented<'_>,
    transform: Affine,
    scale: f64,
    pressed: bool,
) {
    let style = presented.style;
    let bg = presented.bg();
    let border = (style.border != [0.; 4]).then(|| {
        Border::resolve_sides(
            shape,
            style.border_px(scale as f32),
            presented.border_colors(),
            style,
        )
    });
    let inner_border = style
        .has_inner_border()
        .then(|| Border::resolve_inner(shape, presented, scale));
    let fill = border
        .as_ref()
        .or(inner_border.as_ref())
        .map_or(Some(shape), Border::fill_shape);
    for layer in style.shadows.iter().filter(|s| !s.inset) {
        // An inset fill and its border are independently antialiased, so
        // they cannot guarantee full coverage of the shadow at their join.
        let opaque = |color: Color| color.components[3] == 1.;
        let covered = layer.blur == 0.
            && fill == Some(shape)
            && style.gradient.map_or_else(
                || bg.is_some_and(opaque),
                |(a, b, _)| opaque(a) && opaque(b),
            );
        let kind = if covered {
            BoxShadowKind::OutsetUnclipped
        } else {
            BoxShadowKind::Outset
        };
        target.shadow(transform, shape, layer, scale, kind);
    }
    if let Some(fill) = fill {
        if let Some(gradient) = style.gradient {
            target.gradient(transform, fill, gradient);
        } else if let Some(bg) = bg {
            if fill.is_rect() {
                target.rect(transform, fill.rect(), bg);
            } else {
                target.rounded(transform, fill, bg);
            }
        }
        for layer in style.shadows.iter().filter(|s| s.inset) {
            target.shadow(transform, fill, layer, scale, BoxShadowKind::Inset);
        }
        if pressed {
            target.rounded(
                transform,
                fill,
                contrast_ink(style.surface()).with_alpha(0.12),
            );
        }
    }
    if let Some(border) = border {
        target.border(transform, shape, border.widths, border.colors);
    }
}

pub(super) fn draw_gradient(
    target: &mut impl PaintScene,
    transform: Affine,
    shape: BoxShape,
    (from, to, degrees): (Color, Color, i32),
) {
    let (x, y) = f64::from(degrees).to_radians().sin_cos();
    let half = Vec2::new(x, y) * ((shape.width() * x.abs() + shape.height() * y.abs()) / 2.);
    let fill =
        Gradient::new_linear(shape.center() - half, shape.center() + half).with_stops([from, to]);
    if shape.is_continuous() {
        target.fill(Fill::NonZero, transform, &fill, None, &shape.to_path(), AA);
    } else {
        target.fill(Fill::NonZero, transform, &fill, None, &shape.rounded, AA);
    }
}

pub(super) fn draw_shadow(
    target: &mut impl PaintScene,
    transform: Affine,
    shape: BoxShape,
    layer: &ShadowLayer,
    scale: f64,
    kind: BoxShadowKind,
) {
    let offset = layer.offset * scale;
    if shape.is_continuous() {
        let spread = layer.spread * scale;
        let blur = layer.blur * scale;
        let inset = kind == BoxShadowKind::Inset;
        let shadow =
            (blur == 0.).then(|| shape.spread(if inset { -spread } else { spread }) + offset);
        // Clip the receiver exactly, even when the casting field is Gaussian.
        match kind {
            BoxShadowKind::Inset => {
                target.push_clip_layer(Fill::NonZero, transform, &shape.to_path())
            }
            BoxShadowKind::Outset => {
                let rect = shape.rect();
                let bounds = if let Some(shadow) = shadow {
                    shadow.rect().union(rect).inflate(2., 2.)
                } else {
                    let pad = spread.abs() + blur * 2. + 4.;
                    rect.inflate(pad, pad)
                        .union((rect + offset).inflate(pad, pad))
                };
                let mut clip = bounds.to_path(0.1);
                shape.append_to_path(&mut clip);
                target.push_clip_layer(Fill::EvenOdd, transform, &clip);
            }
            BoxShadowKind::OutsetUnclipped => {}
        }
        if let Some(shadow) = shadow {
            if inset {
                let mut path = shape.rect().inflate(2., 2.).to_path(0.1);
                if positive(shadow.rect()) {
                    shadow.append_to_path(&mut path);
                }
                target.fill(Fill::EvenOdd, transform, layer.color, None, &path, AA);
            } else if positive(shadow.rect()) {
                target.fill(
                    Fill::NonZero,
                    transform,
                    layer.color,
                    None,
                    &shadow.to_path(),
                    AA,
                );
            }
        } else {
            target.draw_box_shadow(
                transform,
                &shape.rounded.into(),
                offset,
                spread,
                blur / 2.,
                layer.color,
                if inset {
                    BoxShadowKind::Inset
                } else {
                    BoxShadowKind::OutsetUnclipped
                },
            );
        }
        if kind != BoxShadowKind::OutsetUnclipped {
            target.pop_layer();
        }
        return;
    }
    let shape = shape.rounded;
    if layer.blur != 0. {
        // Cut out the interior even on opaque panels: otherwise the CPU
        // evaluates the Gaussian across the entire hidden surface.
        target.draw_box_shadow(
            transform,
            &shape.into(),
            offset,
            layer.spread * scale,
            layer.blur * scale / 2.,
            layer.color,
            kind,
        );
        return;
    }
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

pub(super) fn stroke_inset(
    target: &mut impl PaintScene,
    shape: BoxShape,
    transform: Affine,
    width: f64,
    color: Color,
    inset: f64,
) {
    if shape.is_continuous() {
        if let Some((outer, inner)) = shape.ring_contours(width, inset) {
            let mut path = outer.to_path();
            if let Some(inner) = inner {
                inner.append_to_path(&mut path);
            }
            target.fill(Fill::EvenOdd, transform, color, None, &path, AA);
        }
        return;
    }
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

pub(super) fn draw_border(
    target: &mut impl PaintScene,
    transform: Affine,
    shape: BoxShape,
    widths: [f64; 4],
    colors: [Color; 4],
) {
    let [t, r, b, l] = widths;
    if shape.is_rect() {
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
    let inner = shape.border_inner(widths);
    let mut path = shape.to_path();
    if let Some(inner) = inner {
        inner.append_to_path(&mut path);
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
    let inner = inner.map_or_else(
        || Rect::from_center_size(outer.center(), (0., 0.)),
        |i| i.rect(),
    );
    let center = inner.center();
    let inside = corners(inner);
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
    pub(super) fn needs_child_clip(&self, scale: f64) -> bool {
        self.clips
            && self.child_len != 0
            && !(self.visual_rect.contains_rect(self.clip)
                && self.visual_rect == self.visual_rect.round()
                && self.transform.as_coeffs()[1] == 0.
                && self.transform.as_coeffs()[2] == 0.
                && self.style.radii(scale).as_single_radius() == Some(0.))
    }

    pub(super) fn has_scrollbars(&self) -> bool {
        self.style.overflow == Overflow::Scroll && self.scroll_min != self.scroll_max
    }
}

impl Painter {
    // The nearest scrolling clip determines the entire chain of highlighted
    // thumbs. Moving between siblings in the same pane needs no redraw.
    pub fn scrollbar_owner(&self, id: Option<NodeId>) -> Option<NodeId> {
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
    pub(super) fn finish_node(&self, id: NodeId, target: &mut impl Target, scale: f64) {
        let item = &self.nodes[&id];
        self.finish_layer(
            id,
            target,
            scale,
            item.transform,
            item.needs_child_clip(scale),
            item.style.box_shape(item.rect, scale),
        );
    }

    pub(super) fn finish_layer(
        &self,
        id: NodeId,
        target: &mut impl Target,
        scale: f64,
        transform: Affine,
        clipped: bool,
        shape: BoxShape,
    ) {
        target.node(Some(id), self);
        let item = &self.nodes[&id];
        let style = &item.style;
        if item.has_scrollbars() {
            let hover = self
                .interaction
                .hovered
                .and_then(|id| self.nodes.get(&id))
                .is_some_and(|h| (item.index..item.subtree_end).contains(&h.index));
            let ink = contrast_ink(item.style.surface());
            for vertical in [true, false] {
                let hot = self.scrollbar_highlight == Some((id, vertical));
                let Some(bar) = item.scrollbar(vertical, scale, hot) else {
                    continue;
                };
                let alpha = if hot {
                    0.58
                } else if hover {
                    0.42
                } else {
                    0.23
                };
                let rect = bar.thumb_rect;
                target.rounded(
                    transform,
                    BoxShape::round(rect.to_rounded_rect(rect.width().min(rect.height()) / 2.)),
                    ink.with_alpha(alpha),
                );
            }
        }
        if clipped {
            target.pop_clip();
        }
        if style.has_inner_border() {
            let inner = Border::resolve_inner(shape, self.presented(item), scale);
            target.border(transform, shape, inner.widths, inner.colors);
        }
        if let Some(ring) = style.ring {
            let inset = if ring.inset {
                0.
            } else {
                -(ring.width + ring.offset) * scale
            };
            target.ring(transform, shape, ring.width * scale, ring.color, inset);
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
            target.ring(transform, shape, width * scale, color, scale);
        }
        if self.motion_clip(item).is_some() {
            target.pop_clip();
        }
        if self.presented(item).opacity().is_some() {
            target.pop_opacity();
        }
    }
}

pub(super) struct Scrollbar {
    pub vertical: bool,
    pub thumb_rect: Rect,
    pub hit_strip: Rect,
    pub track_start: f64,
    pub track_len: f64,
    pub track_travel: f64,
    pub scroll_min: f64,
    pub scroll_max: f64,
}

impl PaintedNode {
    pub(super) fn scrollbar(&self, vertical: bool, scale: f64, hot: bool) -> Option<Scrollbar> {
        let axis = |v: Vec2| if vertical { v.y } else { v.x };
        let (extent, cross, other) = if vertical {
            (
                self.rect.height(),
                self.rect.width(),
                self.scroll_max.x - self.scroll_min.x,
            )
        } else {
            (
                self.rect.width(),
                self.rect.height(),
                self.scroll_max.y - self.scroll_min.y,
            )
        };
        let scroll_min = axis(self.scroll_min);
        let scroll_max = axis(self.scroll_max);
        let range = scroll_max - scroll_min;
        let pad = (3. * scale).round();
        let normal = (4. * scale).round().max(1.);
        let track_len = extent - 2. * pad - if other > 0. { normal + pad } else { 0. };
        if range <= 0. || track_len <= normal || cross < normal + pad {
            return None;
        }
        let length = (track_len * extent / (extent + range))
            .max(18. * scale)
            .round()
            .min(track_len - 1.);
        let track_travel = track_len - length;
        // Keep the fractional position so grabbing a scrolled thumb is reversible.
        let start = pad + track_travel * (axis(self.scroll) - scroll_min) / range;
        let edge = cross - pad;
        let thickness = if hot {
            (6. * scale).round().min(edge)
        } else {
            normal
        };
        let rect = |a, b, c, d| {
            if vertical {
                Rect::new(c, a, d, b)
            } else {
                Rect::new(a, c, b, d)
            }
        };
        Some(Scrollbar {
            vertical,
            thumb_rect: rect(start, start + length, edge - thickness, edge),
            hit_strip: rect(0., pad + track_len + pad, cross - 12. * scale, cross),
            track_start: pad,
            track_len,
            track_travel,
            scroll_min,
            scroll_max,
        })
    }
}
