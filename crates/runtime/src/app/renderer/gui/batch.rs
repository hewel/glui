use super::{
    atlas::Atlas,
    layers::Layers,
    textures::{CopyRect, Gpu, Images},
    vectors::Vectors,
    wgpu::BindGroup,
};
use crate::app::paint::list::Batch;
use anyrender::{Paint, recording::RenderCommand};
use kurbo::Vec2;
use std::{mem::swap, ops::Range};

use anyrender::{BoxShadowKind, NonUniformRoundedRect};
use bytemuck::{Pod, Zeroable};
use kurbo::{Affine, Rect, RoundedRect, RoundedRectRadii};
use peniko::Color;

use crate::app::paint::list::{ClipShape, PaintItem as Item, PaintList};

type Float4 = [f32; 4];

// Storage layout shared with shader.wgsl. Clip links are one-based so a stack
// pop never invalidates an earlier draw and siblings share their ancestors.
#[repr(C, align(16))]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Shape {
    rect: Float4,
    radii: Float4,
    inverse: Float4,
    shift: [f32; 2],
    clip: u32,
    kind: u32,
}

#[repr(C, align(16))]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct Instance {
    shape: Shape,
    bounds: Float4,
    secondary: Float4,
    radii: Float4,
    params: Float4,
    colors: [Float4; 4],
}

const _: () = {
    assert!(size_of::<Shape>() == 64 && align_of::<Shape>() == 16);
    assert!(size_of::<Instance>() == 192 && align_of::<Instance>() == 16);
};

fn coords(r: Rect) -> Float4 {
    [r.x0, r.y0, r.x1, r.y1].map(|x| x as f32)
}
fn radii(r: RoundedRect) -> [f64; 4] {
    let a = r.radii();
    [a.top_left, a.top_right, a.bottom_right, a.bottom_left]
}
fn rounded(rect: Rect, [a, b, c, d]: [f64; 4]) -> RoundedRect {
    rect.to_rounded_rect(RoundedRectRadii::new(a, b, c, d))
}
fn positive(r: Rect) -> bool {
    r.width() > 0. && r.height() > 0.
}

impl Shape {
    fn new(r: RoundedRect, transform: Affine, clip: u32, kind: u32) -> Self {
        let [a, b, c, d, e, f] = transform.inverse().as_coeffs().map(|v| v as f32);
        Self {
            rect: coords(r.rect()),
            radii: radii(r).map(|x| x as f32),
            inverse: [a, b, c, d],
            shift: [e, f],
            clip,
            kind,
        }
    }
}

pub(super) struct Draw {
    pub target: usize,
    pub texture: Option<BindGroup>,
    pub copies: usize,
    pub scissor: [u32; 4],
    pub range: Range<u32>,
}

#[derive(Clone, Copy)]
struct State {
    scissor: Rect,
    clip: u32,
    target: usize,
    depth: usize,
    bounds: Rect,
    alpha: f32,
}

#[derive(Default)]
pub(super) struct Batches {
    pub instances: Vec<Instance>,
    pub clips: Vec<Shape>,
    pub draws: Vec<Draw>,
    stack: Vec<State>,
    pub views: Vec<Float4>,
    pub depths: Vec<usize>,
    pub copies: Vec<CopyRect>,
}

#[derive(Default)]
pub(super) struct Resources {
    pub atlas: Atlas,
    pub images: Images,
    pub vectors: Vectors,
    pub layers: Layers,
    items: Vec<Item>,
    batches: Vec<Batch>,
    scene: anyrender::Scene,
}

impl Resources {
    // Payloads are private to paint. Project just the textured commands through
    // its public lowering API, including assets::draw_image's fit transform.
    fn project(&mut self, list: &mut PaintList) {
        self.scene.commands.clear();
        swap(&mut self.items, &mut list.items);
        swap(&mut self.batches, &mut list.batches);
        for batch in &self.batches {
            for &item in &self.items[batch.items.clone()] {
                if matches!(item, Item::Image(_) | Item::GlyphRun(_)) {
                    list.push(batch.transform, item);
                }
            }
        }
        let clear = list.clear.take();
        list.lower_to(&mut self.scene);
        list.clear = clear;
        list.items.clear();
        list.batches.clear();
        swap(&mut self.items, &mut list.items);
        swap(&mut self.batches, &mut list.batches);
    }
}

impl Batches {
    pub fn lower(
        &mut self,
        gpu: &Gpu,
        res: &mut Resources,
        list: &mut PaintList,
        (w, h): (u32, u32),
    ) {
        self.instances.clear();
        self.clips.clear();
        self.draws.clear();
        self.stack.clear();
        self.views.clear();
        self.depths.clear();
        self.copies.clear();
        self.views.push([0., 0., w as f32, h as f32]);
        self.depths.push(0);
        res.atlas.begin();
        res.images.begin(gpu.frame);
        res.vectors.begin(gpu.frame);
        res.project(list);
        let viewport = Rect::new(0., 0., w.into(), h.into());
        let tile = res.layers.plan(gpu, list, viewport);
        for y in (0..h).step_by(tile as usize) {
            for x in (0..w).step_by(tile as usize) {
                let rect = Rect::new(
                    x.into(),
                    y.into(),
                    (x + tile).min(w).into(),
                    (y + tile).min(h).into(),
                );
                self.tile(gpu, res, list, rect);
            }
        }
    }

    fn tile(&mut self, gpu: &Gpu, res: &mut Resources, list: &PaintList, rect: Rect) {
        let mut state = State {
            scissor: rect,
            clip: 0,
            alpha: 1.,
            target: 0,
            depth: 0,
            bounds: rect,
        };
        let mut commands = res.scene.commands.iter();
        for batch in &list.batches {
            for &item in &list.items[batch.items.clone()] {
                let mut t = batch.transform;
                match item {
                    Item::PushClip(clip) => {
                        self.stack.push(state);
                        let r = match clip {
                            ClipShape::Rect(r) => r.to_rounded_rect(0.),
                            ClipShape::RoundedRect(r) => r,
                        };
                        let bounds = t.transform_rect_bbox(r.rect());
                        state.scissor = state.scissor.intersect(bounds.expand());
                        if t.determinant() == 0. || !positive(r.rect()) {
                            state.scissor = Rect::ZERO;
                        }
                        let [_, b, c, ..] = t.as_coeffs();
                        // Fractional edges need coverage in addition to the conservative scissor.
                        if positive(state.scissor)
                            && (b != 0.
                                || c != 0.
                                || bounds != bounds.round()
                                || r.radii().as_single_radius() != Some(0.))
                        {
                            self.clips.push(Shape::new(r, t, state.clip, 0));
                            state.clip = self.clips.len() as u32;
                        }
                        continue;
                    }
                    Item::PushOpacity { alpha, bounds } => {
                        self.stack.push(state);
                        state.bounds = bounds.intersect(state.scissor);
                        state.scissor = if alpha > 0. {
                            state.bounds.expand()
                        } else {
                            Rect::ZERO
                        };
                        state.alpha = alpha;
                        state.clip = 0;
                        state.depth += 1;
                        if positive(state.scissor) {
                            let surface = res.layers.get(state.depth);
                            state.target = self.views.len();
                            self.views.push([
                                state.scissor.x0 as f32,
                                state.scissor.y0 as f32,
                                surface.texture.width() as f32,
                                surface.texture.height() as f32,
                            ]);
                            self.depths.push(state.depth);
                            // An empty range still clears a reused attachment.
                            self.draws.push(Draw {
                                target: state.target,
                                texture: None,
                                copies: self.copies.len(),
                                scissor: [0; 4],
                                range: 0..0,
                            });
                        }
                        continue;
                    }
                    Item::PopOpacity => {
                        let child = state;
                        state = self.stack.pop().unwrap();
                        if positive(child.scissor) {
                            self.quad(
                                state,
                                Affine::IDENTITY,
                                child.bounds,
                                -child.scissor.origin().to_vec2(),
                                [child.alpha; 4],
                                false,
                                &res.layers.get(child.depth).binding,
                                self.copies.len(),
                            );
                        }
                        continue;
                    }
                    Item::PopClip => {
                        state = self.stack.pop().unwrap();
                        continue;
                    }
                    Item::GlyphRun(_) | Item::Image(_) => {
                        let command = commands.next().unwrap();
                        if !positive(state.scissor) || t.determinant() == 0. {
                            continue;
                        }
                        let mut copies = std::mem::take(&mut self.copies);
                        match command {
                            RenderCommand::GlyphRun(run) => {
                                let Paint::Solid(ink) = run.brush else {
                                    unreachable!()
                                };
                                let tint = color(ink);
                                res.atlas.run(
                                    gpu,
                                    run,
                                    state.scissor,
                                    &mut copies,
                                    |texture, r, offset, mask, n| {
                                        self.quad(
                                            state,
                                            Affine::IDENTITY,
                                            r,
                                            offset,
                                            if mask { tint } else { [tint[3]; 4] },
                                            mask,
                                            texture,
                                            n,
                                        );
                                    },
                                );
                            }
                            RenderCommand::Fill(fill) => {
                                let Paint::Image(brush) = &fill.brush else {
                                    unreachable!()
                                };
                                let image = &brush.image;
                                let r = Rect::new(0., 0., image.width.into(), image.height.into());
                                if positive(
                                    fill.transform
                                        .transform_rect_bbox(r)
                                        .intersect(state.scissor),
                                ) {
                                    if let Some(texture) = res.images.get(gpu, image, &mut copies) {
                                        self.quad(
                                            state,
                                            fill.transform,
                                            r,
                                            Vec2::ZERO,
                                            [1.; 4],
                                            false,
                                            texture,
                                            copies.len(),
                                        );
                                    } else {
                                        res.images.stream(
                                            gpu,
                                            image,
                                            |texture, [x, y, w, h], [a, b], copies| {
                                                self.quad(
                                                    state,
                                                    fill.transform,
                                                    Rect::new(
                                                        x.into(),
                                                        y.into(),
                                                        (x + w).into(),
                                                        (y + h).into(),
                                                    ),
                                                    -Vec2::new(a.into(), b.into()),
                                                    [1.; 4],
                                                    false,
                                                    texture,
                                                    copies.len(),
                                                );
                                            },
                                            &mut copies,
                                        );
                                    }
                                }
                            }
                            _ => unreachable!(),
                        }
                        self.copies = copies;
                        continue;
                    }
                    _ if !positive(state.scissor) || t.determinant() == 0. => {
                        continue;
                    }
                    Item::Vector(i) => {
                        let mut copies = std::mem::take(&mut self.copies);
                        res.vectors.get(
                            gpu,
                            &list.vectors[i],
                            &list.sources,
                            t,
                            state.scissor,
                            &mut copies,
                            |texture, rect, n| {
                                self.quad(
                                    state,
                                    Affine::IDENTITY,
                                    rect,
                                    -rect.origin().to_vec2(),
                                    [1.; 4],
                                    false,
                                    texture,
                                    n,
                                );
                            },
                        );
                        self.copies = copies;
                        continue;
                    }
                    _ => {}
                }
                let mut inst = Instance::zeroed();
                let (shape, kind, ink) = match item {
                    Item::Rect(r, c) => (r.to_rounded_rect(0.), 0, c),
                    Item::RoundedRect(r, c) => (r, 0, c),
                    Item::Line(l, width, c) => {
                        let v = l.p1 - l.p0;
                        let len = v.hypot();
                        if width <= 0. || len == 0. {
                            continue;
                        }
                        t = t * Affine::translate(l.p0.to_vec2()) * Affine::rotate(v.atan2());
                        let half = width / 2.;
                        (RoundedRect::new(-half, -half, len + half, half, half), 0, c)
                    }
                    Item::LinearGradient(i) => {
                        let (r, (from, to, degrees)) = list.gradients[i];
                        let (x, y) = f64::from(degrees).to_radians().sin_cos();
                        let span = r.width() * x.abs() + r.height() * y.abs();
                        inst.params = [(x / span) as f32, (y / span) as f32, 0., 0.];
                        inst.colors[1] = color(to);
                        (r, 1, from)
                    }
                    Item::Border(i) => {
                        let border = &list.borders[i];
                        let [top, right, bottom, left] = border.widths;
                        let Some(first) = border.widths.iter().position(|w| *w > 0.) else {
                            continue;
                        };
                        let r = border.shape.rect();
                        let inner = Rect::new(r.x0 + left, r.y0 + top, r.x1 - right, r.y1 - bottom);
                        let mut a = radii(border.shape);
                        for (radius, inset) in a.iter_mut().zip([
                            top.max(left),
                            top.max(right),
                            bottom.max(right),
                            bottom.max(left),
                        ]) {
                            *radius = (*radius - inset).max(0.);
                        }
                        inst.hole(inner, a);
                        let ink = border.colors[first];
                        if (0..4).all(|i| border.widths[i] == 0. || border.colors[i] == ink) {
                            (border.shape, 2, ink)
                        } else {
                            inst.colors = border.colors.map(color);
                            inst.params = border.widths.map(|v| v as f32);
                            (border.shape, 3, border.colors[0])
                        }
                    }
                    Item::Ring(i) => {
                        let ring = &list.rings[i];
                        let half = ring.width / 2.;
                        let d = half + ring.inset;
                        let center = ring.shape.rect().inflate(-d, -d);
                        if !positive(center) || half <= 0. {
                            continue;
                        }
                        let adjust =
                            |r: f64, delta: f64| if r == 0. { 0. } else { (r + delta).max(0.) };
                        let a = radii(rounded(center, radii(ring.shape).map(|r| adjust(r, -d))));
                        inst.hole(center.inflate(-half, -half), a.map(|r| adjust(r, -half)));
                        (
                            rounded(center.inflate(half, half), a.map(|r| adjust(r, half))),
                            2,
                            ring.color,
                        )
                    }
                    Item::BoxShadow(i) => {
                        let s = &list.shadows[i];
                        let layer = &s.layer;
                        let spread = if s.kind == BoxShadowKind::Inset {
                            -layer.spread
                        } else {
                            layer.spread
                        };
                        let shadow = NonUniformRoundedRect::from(s.shape).spread(spread);
                        inst.secondary = coords(shadow.rect + layer.offset);
                        if layer.blur > 0. {
                            inst.blur(&shadow, (layer.blur * 0.5) as f32);
                        } else {
                            let a = shadow.radii;
                            inst.radii = [
                                a.top_left.x,
                                a.top_right.x,
                                a.bottom_right.x,
                                a.bottom_left.x,
                            ]
                            .map(|x| x as f32);
                        }
                        let kind = match s.kind {
                            BoxShadowKind::Outset => 4,
                            BoxShadowKind::Inset => 5,
                            BoxShadowKind::OutsetUnclipped => 6,
                        };
                        (s.shape, kind, layer.color)
                    }
                    _ => unreachable!(),
                };
                let bounds = if kind == 4 || kind == 6 {
                    let [a, b, c, d] = inst.secondary.map(f64::from);
                    let pad = 3. * f64::from(inst.params[0]);
                    Rect::new(a, b, c, d).inflate(pad, pad)
                } else {
                    shape.rect()
                };
                let visible = t.transform_rect_bbox(bounds).intersect(state.scissor);
                if !positive(visible) {
                    continue;
                }
                inst.shape = Shape::new(shape, t, state.clip, kind);
                inst.bounds = coords(visible.expand());
                inst.colors[0] = color(ink);
                self.push(state, inst, None, self.copies.len());
            }
        }
        debug_assert!(self.stack.is_empty());
    }

    fn quad(
        &mut self,
        state: State,
        t: Affine,
        r: Rect,
        offset: Vec2,
        tint: Float4,
        mask: bool,
        texture: &BindGroup,
        copies: usize,
    ) {
        let visible = t.transform_rect_bbox(r).intersect(state.scissor);
        if !positive(visible) {
            return;
        }
        let mut inst = Instance::zeroed();
        inst.shape = Shape::new(
            r.to_rounded_rect(0.),
            t,
            state.clip,
            if mask { 7 } else { 8 },
        );
        inst.bounds = coords(visible.expand());
        inst.colors[0] = tint;
        inst.params = [offset.x as f32, offset.y as f32, 0., 0.];
        self.push(state, inst, Some(texture), copies);
    }

    fn push(&mut self, state: State, inst: Instance, texture: Option<&BindGroup>, copies: usize) {
        let r = state.scissor;
        let scissor = [
            r.x0 as u32,
            r.y0 as u32,
            r.width() as u32,
            r.height() as u32,
        ];
        let start = self.instances.len() as u32;
        self.instances.push(inst);
        if let Some(last) = self.draws.last_mut()
            && last.scissor == scissor
            && last.target == state.target
            && last.texture.as_ref() == texture
            && last.copies == copies
        {
            last.range.end += 1;
        } else {
            self.draws.push(Draw {
                target: state.target,
                texture: texture.cloned(),
                copies,
                scissor,
                range: start..start + 1,
            });
        }
    }
}

fn color(c: Color) -> Float4 {
    let [r, g, b, a] = c.components;
    [r * a, g * a, b * a, a]
}

impl Instance {
    // Precompute Vello's effective superellipse and aspect correction once
    // per shadow. Blurred boxes use a single averaged radius on both backends.
    fn blur(&mut self, shadow: &NonUniformRoundedRect, sigma: f32) {
        let sigma = sigma.max(1e-6);
        let w = shadow.rect.width() as f32;
        let h = shadow.rect.height() as f32;
        let limit = 0.5 * w.min(h);
        let radius = (shadow.average_radius() as f32).min(limit);
        let r0 = radius.hypot(1.15 * sigma).min(limit);
        let r1 = radius.hypot(2. * sigma).min(limit);
        let decay = |edge: f32| (-(0.5 * edge / sigma).powi(2)).exp();
        let delta = 1.25 * sigma * (decay(w) - decay(h));
        self.params = [sigma, radius, r1, 2. * r1 / r0.max(1e-6)];
        self.radii = [
            0.5 * (w + delta.min(0.)),
            0.5 * (h - delta.max(0.)),
            w.min(h),
            0.,
        ];
    }

    fn hole(&mut self, r: Rect, a: [f64; 4]) {
        if positive(r) {
            self.secondary = coords(r);
            self.radii = radii(rounded(r, a)).map(|x| x as f32);
        }
    }
}
