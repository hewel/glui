use std::{
    f64::consts::{FRAC_PI_2, FRAC_PI_4},
    ops::{Add, Deref},
};

use anyrender::NonUniformRoundedRect;
use kurbo::{Arc, BezPath, PathEl, Point, Rect, RoundedRect, RoundedRectRadii, Shape, Vec2};

use super::positive;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CornerShape {
    #[default]
    Round,
    Continuous,
}

pub const CONTINUOUS_SMOOTHING: f64 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxShape {
    pub rounded: RoundedRect,
    pub corners: CornerShape,
}

// Share the underlying box accessors (notably shape.rect()) while retaining
// BoxShape::rect(rect) as the square-corner constructor.
impl Deref for BoxShape {
    type Target = RoundedRect;
    fn deref(&self) -> &RoundedRect {
        &self.rounded
    }
}

impl Add<Vec2> for BoxShape {
    type Output = Self;
    fn add(self, offset: Vec2) -> Self {
        self.translate(offset)
    }
}

impl BoxShape {
    pub fn new(rounded: RoundedRect, corners: CornerShape) -> Self {
        Self { rounded, corners }
    }
    pub fn round(rounded: RoundedRect) -> Self {
        Self::new(rounded, CornerShape::Round)
    }
    pub fn rect(rect: Rect) -> Self {
        Self::round(rect.to_rounded_rect(0.))
    }
    pub fn is_rect(&self) -> bool {
        self.radii().as_single_radius() == Some(0.)
    }
    pub fn is_continuous(&self) -> bool {
        self.corners == CornerShape::Continuous
    }
    pub fn translate(self, offset: Vec2) -> Self {
        Self::new(self.rounded + offset, self.corners)
    }

    pub fn border_inner(&self, [t, r, b, l]: [f64; 4]) -> Option<Self> {
        let outer = self.rect();
        let inner = Rect::new(outer.x0 + l, outer.y0 + t, outer.x1 - r, outer.y1 - b);
        if !positive(inner) {
            return None;
        }
        let a = self.radii();
        let radii = RoundedRectRadii::new(
            (a.top_left - l.max(t)).max(0.),
            (a.top_right - r.max(t)).max(0.),
            (a.bottom_right - r.max(b)).max(0.),
            (a.bottom_left - l.max(b)).max(0.),
        );
        Some(Self::new(inner.to_rounded_rect(radii), self.corners))
    }

    // Clamp at the stroke center before offsetting either contour. A sharp
    // center join stays sharp even on the outside of the stroke.
    fn offset_contour(&self, delta: f64) -> Option<Self> {
        let rect = self.rect().inflate(delta, delta);
        if !positive(rect) {
            return None;
        }
        let adjust = |r: f64| if r == 0. { 0. } else { (r + delta).max(0.) };
        let r = self.radii();
        let radii = RoundedRectRadii::new(
            adjust(r.top_left),
            adjust(r.top_right),
            adjust(r.bottom_right),
            adjust(r.bottom_left),
        );
        Some(Self::new(rect.to_rounded_rect(radii), self.corners))
    }

    pub fn ring_contours(&self, width: f64, inset: f64) -> Option<(Self, Option<Self>)> {
        if width <= 0. {
            return None;
        }
        let half = width / 2.;
        let center = self.offset_contour(-(half + inset))?;
        Some((center.offset_contour(half)?, center.offset_contour(-half)))
    }

    pub fn spread(&self, spread: f64) -> Self {
        let shadow = NonUniformRoundedRect::from(self.rounded).spread(spread);
        let a = shadow.radii;
        let radii = RoundedRectRadii::new(
            a.top_left.x,
            a.top_right.x,
            a.bottom_right.x,
            a.bottom_left.x,
        );
        Self::new(shadow.rect.to_rounded_rect(radii), self.corners)
    }

    pub fn contains(&self, point: Point) -> bool {
        let rect = self.rect();
        if !rect.contains(point) {
            return false;
        }
        if !self.is_continuous() {
            return self.rounded.contains(point);
        }
        let v = point - rect.center();
        let a = self.radii();
        let r = match (v.x > 0., v.y > 0.) {
            (false, false) => a.top_left,
            (true, false) => a.top_right,
            (true, true) => a.bottom_right,
            (false, true) => a.bottom_left,
        };
        if r <= 0. {
            return true;
        }
        let hw = rect.width() * 0.5;
        let hh = rect.height() * 0.5;
        let (u, w) = (hw - v.x.abs(), hh - v.y.abs());
        let (sx, sy) = (smoothing(hw, r), smoothing(hh, r));
        if u >= (1. + sx) * r || w >= (1. + sy) * r {
            return true;
        }
        let (ox, oy) = (r - u, r - w);
        if ox <= 0. && oy <= 0. {
            return true;
        }
        for (s, along, depth, x, y) in [(sx, u, w, ox, oy), (sy, w, u, oy, ox)] {
            if s > 0. {
                let edge = Shoulder::new(s, r);
                if x * edge.cos < y * edge.sin {
                    if depth >= edge.d {
                        return true;
                    }
                    // Only the final control point leaves the edge: depth = d t³.
                    let t = (depth / edge.d).cbrt();
                    return edge.p - along <= edge.b3 * (2. * t - t * t) + edge.c * t * t * t;
                }
            }
        }
        ox * ox + oy * oy <= r * r
    }

    pub fn to_path(&self) -> BezPath {
        if !self.is_continuous() {
            return self.rounded.to_path(0.1);
        }
        let mut path = BezPath::new();
        self.append_to_path(&mut path);
        path
    }

    pub fn append_to_path(&self, path: &mut BezPath) {
        if !self.is_continuous() {
            path.extend(self.rounded.path_elements(0.1));
            return;
        }
        let rect = self.rect();
        let Rect { x0, y0, x1, y1 } = rect;
        let hw = rect.width() * 0.5;
        let hh = rect.height() * 0.5;
        let a = self.radii();
        let start = x0 + (1. + smoothing(hw, a.top_left)) * a.top_left;
        path.move_to((start, y0));
        // Rotate the incoming/outgoing edge frame clockwise at each vertex.
        for (i, r) in [a.top_right, a.bottom_right, a.bottom_left, a.top_left]
            .into_iter()
            .enumerate()
        {
            let map = |u: f64, w: f64| match i {
                0 => Point::new(x1 - u, y0 + w),
                1 => Point::new(x1 - w, y1 - u),
                2 => Point::new(x0 + u, y1 - w),
                _ => Point::new(x0 + w, y0 + u),
            };
            let (h1, h2) = if i % 2 == 0 { (hw, hh) } else { (hh, hw) };
            let x = Shoulder::new(smoothing(h1, r), r);
            let y = Shoulder::new(smoothing(h2, r), r);
            let entry = map(x.p, 0.);
            if !matches!(path.elements().last(), Some(PathEl::MoveTo(p) | PathEl::CurveTo(_, _, p)) if *p == entry)
            {
                path.line_to(entry);
            }
            if r <= 0. {
                continue;
            }
            if x.beta > 0. {
                path.curve_to(
                    map(x.p - x.a(), 0.),
                    map(x.p - x.b3, 0.),
                    map(r * (1. - x.sin), x.d),
                );
            }
            let sweep = FRAC_PI_2 - x.beta - y.beta;
            if sweep > 1e-7 {
                let arc = Arc::new((r, r), (r, r), -FRAC_PI_2 - x.beta, -sweep, 0.);
                arc.to_cubic_beziers(0.01, |a, b, c| {
                    path.curve_to(map(a.x, a.y), map(b.x, b.y), map(c.x, c.y))
                });
                // Pin the shared junction rather than accumulating angle roundoff.
                if let Some(PathEl::CurveTo(_, _, end)) = path.elements_mut().last_mut() {
                    *end = map(y.d, r * (1. - y.sin));
                }
            }
            if y.beta > 0. {
                path.curve_to(map(0., y.p - y.b3), map(0., y.p - y.a()), map(0., y.p));
            }
        }
        path.close_path();
    }
}

fn smoothing(half: f64, r: f64) -> f64 {
    if r <= 0. {
        return 0.;
    }
    let s = (half / r - 1.).clamp(0., CONTINUOUS_SMOOTHING);
    if s < 1e-6 { 0. } else { s }
}

struct Shoulder {
    beta: f64,
    sin: f64,
    cos: f64,
    p: f64,
    c: f64,
    d: f64,
    b3: f64,
}

impl Shoulder {
    fn new(s: f64, r: f64) -> Self {
        let beta = FRAC_PI_4 * s;
        let (sin, cos) = beta.sin_cos();
        let c = r * (beta * 0.5).tan() * cos;
        Self {
            beta,
            sin,
            cos,
            p: (1. + s) * r,
            c,
            d: r * (1. - cos),
            b3: r * (s + sin) - c,
        }
    }
    fn a(&self) -> f64 {
        2. * (self.b3 / 3.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::{ParamCurveNearest, flatten};

    fn continuous(w: f64, h: f64, radii: impl Into<RoundedRectRadii>) -> BoxShape {
        BoxShape::new(
            Rect::new(0., 0., w, h).to_rounded_rect(radii),
            CornerShape::Continuous,
        )
    }

    #[test]
    fn shoulders_meet_the_arc_at_exact_tangent_junctions() {
        let path = continuous(100., 50., 20.).to_path();
        assert!(path.area() > 0.);
        let e = path.elements();
        assert_eq!(e[0], PathEl::MoveTo(Point::new(32., 0.)));
        assert_eq!(e[1], PathEl::LineTo(Point::new(68., 0.)));
        let (sx, cx) = (FRAC_PI_4 * 0.6).sin_cos();
        let (sy, cy) = (FRAC_PI_4 * 0.25).sin_cos();
        let jx = Point::new(100. - 20. * (1. - sx), 20. * (1. - cx));
        let jy = Point::new(100. - 20. * (1. - cy), 20. * (1. - sy));
        for (junction, tangent) in [(jx, Vec2::new(cx, sx)), (jy, Vec2::new(sy, cy))] {
            let i = e
                .iter()
                .position(|el| matches!(el, PathEl::CurveTo(_, _, end) if *end == junction))
                .unwrap();
            let PathEl::CurveTo(_, before, _) = e[i] else {
                unreachable!()
            };
            let PathEl::CurveTo(after, _, end) = e[i + 1] else {
                panic!()
            };
            for direction in [junction - before, after - junction] {
                assert!((direction.normalize() - tangent).hypot() < 1e-12);
            }
            if junction == jy {
                assert_eq!(end, Point::new(100., 25.));
            }
        }
        assert_eq!(e.last(), Some(&PathEl::ClosePath));
    }

    #[test]
    fn shoulders_stay_in_quadrants_through_capsule_and_circle() {
        let mut previous: Option<f64> = None;
        for i in (0..=1040).rev() {
            let w = 40. + (i as f64 * 0.05).min(26.);
            let h = 40. + (i as f64 * 0.05 - 26.).max(0.);
            let asymmetric = continuous(w, h, RoundedRectRadii::new(0., 3., 80., 9.));
            let a = asymmetric.radii();
            for r in [a.top_left, a.top_right, a.bottom_right, a.bottom_left] {
                for half in [w / 2., h / 2.] {
                    assert!((1. + smoothing(half, r)) * r <= half + 1e-12);
                }
            }
            assert!(asymmetric.to_path().is_finite());
            let path = continuous(w, h, 20.).to_path();
            assert!(path.is_finite());
            let area = path.area();
            if let Some(last) = previous {
                assert!((last - area).abs() < 4., "{w} × {h}: {last} -> {area}");
            }
            previous = Some(area);
        }
        assert!((previous.unwrap() - std::f64::consts::PI * 400.).abs() < 0.5);
    }

    #[test]
    fn analytic_hits_match_flattened_contours() {
        for shape in [
            continuous(84., 68., 20.),
            continuous(72., 45., RoundedRectRadii::new(0., 3., 80., 9.)),
            continuous(64., 40., 20.),
            continuous(40., 53., 20.),
            continuous(40., 40., 20.),
        ] {
            let mut flat = BezPath::new();
            flatten(shape.to_path(), 0.002, |el| flat.push(el));
            let mut excluded = 0;
            for y in -1..=(shape.height() * 2.) as i32 {
                for x in -1..=(shape.width() * 2.) as i32 {
                    let p = Point::new(x as f64 * 0.5 + 0.07, y as f64 * 0.5 + 0.04);
                    let hit = shape.contains(p);
                    let round = shape.rounded.contains(p);
                    assert!(!hit || round, "{shape:?} {p:?}");
                    excluded += usize::from(round && !hit);
                    if hit != flat.contains(p) {
                        // Only the arc approximation and flattening can move the boundary.
                        assert!(
                            flat.segments()
                                .any(|s| s.nearest(p, 1e-6).distance_sq <= 0.012_f64.powi(2)),
                            "{shape:?} {p:?}"
                        );
                    }
                }
            }
            if shape.width() != shape.height() {
                assert!(excluded > 0, "{shape:?}");
            }
            for p in [
                shape.center(),
                Point::new(shape.width() / 2., 0.),
                Point::new(0., shape.height() / 2.),
            ] {
                assert!(shape.contains(p));
            }
        }
    }

    #[test]
    fn contour_offsets_preserve_corner_mode_and_handle_collapsed_holes() {
        let shape = continuous(50., 24., RoundedRectRadii::new(0., 3., 80., 9.));
        let inner = shape.border_inner([1., 2., 4., 3.]).unwrap();
        assert!(inner.is_continuous());
        assert_eq!(inner.radii(), RoundedRectRadii::new(0., 1., 8., 5.));
        assert!(shape.border_inner([12.; 4]).is_none());
        assert!(shape.ring_contours(0., 0.).is_none());
        assert!(shape.ring_contours(2., 11.).is_none());
        let (outer, hole) = shape.ring_contours(12., 0.).unwrap();
        assert!(outer.is_continuous() && hole.is_none());
        assert_eq!(outer.radii().top_right, 0.);
        let spread = shape.spread(2.) + Vec2::new(3., 4.);
        assert!(spread.is_continuous());
        assert_eq!(spread.rect(), Rect::new(1., 2., 55., 30.));
        assert_eq!(spread.radii().top_left, 0.);
    }
}
