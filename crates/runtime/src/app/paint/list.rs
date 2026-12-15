//! Typed painter output. Only the compatibility lowering needs to know which
//! draws the immediate renderer would have replayed from local path fragments.
#![cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "opt-in backend, not used by the immediate renderers"
    )
)]
use super::{
    AA, Asset, Node, NodeId, PaintFragment, PaintedNode, Painter, TextBlock, assets, decorations,
    text,
};
use crate::app::{canvas, style::ShadowLayer};
use anyrender::{BoxShadowKind, Glyph, GlyphPixelSnap, PaintScene};
use kurbo::{Affine, Line, Rect, RoundedRect, Stroke, Vec2};
use peniko::{BlendMode, Color, Fill, FontData, ImageBrush};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
};

#[derive(Clone, Copy)]
pub(in crate::app) enum ClipShape {
    Rect(Rect),
    RoundedRect(RoundedRect),
}

// Keep large or owning payloads off the command stream. Geometry is local to
// the batch transform, including for clips; opacity bounds are in device space.
#[derive(Clone, Copy)]
pub(in crate::app) enum PaintItem {
    Rect(Rect, Color),
    RoundedRect(RoundedRect, Color),
    LinearGradient(usize),
    Border(usize),
    Ring(usize),
    BoxShadow(usize),
    GlyphRun(usize),
    Line(Line, f64, Color),
    Image(usize),
    Vector(usize),
    PushClip(ClipShape),
    PopClip,
    PushOpacity { alpha: f32, bounds: Rect },
    PopOpacity,
}

pub(in crate::app) struct Batch {
    pub node_id: Option<NodeId>,
    pub transform: Affine,
    pub items: Range<usize>,
    local_fragment: bool,
}

pub(in crate::app) struct Border {
    pub shape: RoundedRect,
    pub widths: [f64; 4],
    pub colors: [Color; 4],
}
pub(in crate::app) struct Ring {
    pub shape: RoundedRect,
    pub width: f64,
    pub color: Color,
    pub inset: f64,
}
pub(in crate::app) struct BoxShadow {
    pub shape: RoundedRect,
    pub layer: ShadowLayer,
    pub kind: BoxShadowKind,
}
pub(super) struct GlyphRun {
    pub font: FontData,
    pub font_size: f32,
    pub pixel_snap: GlyphPixelSnap,
    pub glyph_transform: Option<Affine>,
    pub color: Color,
    pub coords: Range<usize>,
    pub glyphs: Range<usize>,
}
pub(in crate::app) enum VectorSource {
    Icon(&'static str, Color),
    Canvas { source: Range<usize>, hash: u64 },
}
pub(in crate::app) struct Vector {
    pub bounds: Rect,
    pub scale: f64,
    pub source: VectorSource,
}

impl Vector {
    pub(in crate::app) fn draw(
        &self,
        target: &mut impl PaintScene,
        sources: &str,
        bounds: Rect,
        t: Affine,
    ) {
        match &self.source {
            VectorSource::Icon(name, ink) => {
                Asset::Icon(name).draw(target, bounds, t, *ink, self.scale)
            }
            VectorSource::Canvas { source, .. } => {
                canvas::draw(target, &sources[source.clone()], bounds, t, self.scale)
            }
        }
    }
}

#[derive(Default)]
pub(in crate::app) struct PaintList {
    pub viewport: Rect,
    pub clear: Option<Color>,
    pub(in crate::app) items: Vec<PaintItem>,
    pub(in crate::app) batches: Vec<Batch>,
    pub(in crate::app) gradients: Vec<(RoundedRect, (Color, Color, i32))>,
    pub(in crate::app) borders: Vec<Border>,
    pub(in crate::app) rings: Vec<Ring>,
    pub(in crate::app) shadows: Vec<BoxShadow>,
    pub(super) runs: Vec<GlyphRun>,
    pub(super) glyphs: Vec<Glyph>,
    pub(super) coords: Vec<i16>,
    pub(super) images: Vec<(Rect, ImageBrush)>,
    pub(in crate::app) vectors: Vec<Vector>,
    pub(in crate::app) sources: String,
    node: Option<NodeId>,
    local_fragment: bool,
}

impl PaintList {
    pub fn clear(&mut self) {
        self.viewport = Rect::ZERO;
        self.clear = None;
        self.node = None;
        self.local_fragment = false;
        self.items.clear();
        self.batches.clear();
        self.gradients.clear();
        self.borders.clear();
        self.rings.clear();
        self.shadows.clear();
        self.runs.clear();
        self.glyphs.clear();
        self.coords.clear();
        self.images.clear();
        self.vectors.clear();
        self.sources.clear();
    }
    pub(in crate::app) fn push(&mut self, transform: Affine, item: PaintItem) {
        let end = self.items.len();
        if let Some(batch) = self.batches.last_mut()
            && batch.node_id == self.node
            && (batch.transform == transform
                || matches!(item, PaintItem::PopClip | PaintItem::PopOpacity))
            && batch.local_fragment == self.local_fragment
        {
            batch.items.end += 1;
        } else {
            self.batches.push(Batch {
                node_id: self.node,
                transform,
                items: end..end + 1,
                local_fragment: self.local_fragment,
            });
        }
        self.items.push(item);
    }
    pub fn lower_to(&self, target: &mut impl PaintScene) {
        target.background(self.viewport, self.clear);
        let mut scratch = PaintFragment::new();
        for batch in &self.batches {
            let items = &self.items[batch.items.clone()];
            if batch.local_fragment {
                // Match anyrender's path tolerance, clip isolation and matrix
                // multiplication order, but only at the compatibility boundary.
                scratch.reset();
                self.lower_batch(&mut scratch, items, Affine::IDENTITY);
                scratch.replay(target, batch.transform);
            } else {
                self.lower_batch(target, items, batch.transform);
            }
        }
    }
    fn lower_batch(&self, target: &mut impl PaintScene, items: &[PaintItem], t: Affine) {
        use PaintItem::*;
        for &item in items {
            match item {
                Rect(r, c) => target.rect(t, r, c),
                RoundedRect(r, c) => target.rounded(t, r, c),
                LinearGradient(i) => {
                    let (r, g) = self.gradients[i];
                    target.gradient(t, r, g)
                }
                Border(i) => {
                    let b = &self.borders[i];
                    target.border(t, b.shape, b.widths, b.colors)
                }
                Ring(i) => {
                    let r = &self.rings[i];
                    target.ring(t, r.shape, r.width, r.color, r.inset)
                }
                BoxShadow(i) => {
                    let s = &self.shadows[i];
                    target.shadow(t, s.shape, &s.layer, 1., s.kind)
                }
                GlyphRun(i) => {
                    let r = &self.runs[i];
                    target.draw_glyphs(
                        &r.font,
                        r.font_size,
                        r.pixel_snap,
                        &self.coords[r.coords.clone()],
                        Vec2::ZERO,
                        Fill::NonZero,
                        r.color,
                        1.,
                        t,
                        r.glyph_transform,
                        self.glyphs[r.glyphs.clone()].iter().copied(),
                        AA,
                    )
                }
                Line(l, w, c) => target.line(t, l, w, c),
                Image(i) => {
                    let (rect, image) = &self.images[i];
                    assets::draw_image(target, image, *rect, t)
                }
                Vector(i) => {
                    let v = &self.vectors[i];
                    v.draw(target, &self.sources, v.bounds, t);
                }
                PushClip(shape) => target.clip(t, shape),
                PopClip => target.pop_clip(),
                PushOpacity { alpha, bounds } => target.opacity(alpha, bounds),
                PopOpacity => target.pop_opacity(),
            }
        }
    }
}

/// Static dispatch keeps the immediate path on the original backend and caches.
pub(super) trait Target {
    fn node(&mut self, _id: Option<NodeId>) {}
    fn background(&mut self, viewport: Rect, color: Option<Color>);
    fn cached_node(
        &mut self,
        painter: &Painter,
        node: &Node,
        item: &PaintedNode,
        scale: f64,
        t: Affine,
    );
    fn label(&mut self, label: &TextBlock, t: Affine, ink: Color);
    fn rect(&mut self, t: Affine, r: Rect, c: Color);
    fn rounded(&mut self, t: Affine, r: RoundedRect, c: Color);
    fn gradient(&mut self, t: Affine, r: RoundedRect, g: (Color, Color, i32));
    fn border(&mut self, t: Affine, r: RoundedRect, widths: [f64; 4], colors: [Color; 4]);
    fn ring(&mut self, t: Affine, r: RoundedRect, width: f64, color: Color, inset: f64);
    fn shadow(
        &mut self,
        t: Affine,
        r: RoundedRect,
        layer: &ShadowLayer,
        scale: f64,
        kind: BoxShadowKind,
    );
    fn glyph_run(
        &mut self,
        font: &FontData,
        size: f32,
        coords: &[i16],
        color: Color,
        t: Affine,
        skew: Option<Affine>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
    );
    fn line(&mut self, t: Affine, l: Line, width: f64, color: Color);
    fn asset(&mut self, asset: &Asset, rect: Rect, t: Affine, ink: Color, scale: f64);
    fn canvas(&mut self, source: &str, rect: Rect, t: Affine, scale: f64);
    fn clip(&mut self, t: Affine, shape: ClipShape);
    fn pop_clip(&mut self);
    fn opacity(&mut self, alpha: f32, bounds: Rect);
    fn pop_opacity(&mut self);
}

impl<S: PaintScene> Target for S {
    fn background(&mut self, viewport: Rect, color: Option<Color>) {
        if let Some(c) = color {
            self.rect(Affine::IDENTITY, viewport, c)
        }
    }
    fn cached_node(
        &mut self,
        painter: &Painter,
        node: &Node,
        item: &PaintedNode,
        scale: f64,
        t: Affine,
    ) {
        painter.paint_cached(node, item, self, scale, t)
    }
    fn label(&mut self, label: &TextBlock, t: Affine, ink: Color) {
        label.draw(self, t, ink)
    }
    fn rect(&mut self, t: Affine, r: Rect, c: Color) {
        self.fill(Fill::NonZero, t, c, None, &r, AA)
    }
    fn rounded(&mut self, t: Affine, r: RoundedRect, c: Color) {
        self.fill(Fill::NonZero, t, c, None, &r, AA)
    }
    fn gradient(&mut self, t: Affine, r: RoundedRect, g: (Color, Color, i32)) {
        decorations::draw_gradient(self, t, r, g)
    }
    fn border(&mut self, t: Affine, r: RoundedRect, widths: [f64; 4], colors: [Color; 4]) {
        decorations::draw_border(self, t, r, widths, colors)
    }
    fn ring(&mut self, t: Affine, r: RoundedRect, width: f64, color: Color, inset: f64) {
        decorations::stroke_inset(self, r, t, width, color, inset)
    }
    fn shadow(
        &mut self,
        t: Affine,
        r: RoundedRect,
        layer: &ShadowLayer,
        scale: f64,
        kind: BoxShadowKind,
    ) {
        decorations::draw_shadow(self, t, r, layer, scale, kind)
    }
    fn glyph_run(
        &mut self,
        font: &FontData,
        size: f32,
        coords: &[i16],
        color: Color,
        t: Affine,
        skew: Option<Affine>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
    ) {
        self.draw_glyphs(
            font,
            size,
            GlyphPixelSnap::Hinted,
            coords,
            Vec2::ZERO,
            Fill::NonZero,
            color,
            1.,
            t,
            skew,
            glyphs,
            AA,
        )
    }
    fn line(&mut self, t: Affine, l: Line, width: f64, color: Color) {
        self.stroke(&Stroke::new(width), t, color, None, &l, AA)
    }
    fn asset(&mut self, asset: &Asset, rect: Rect, t: Affine, ink: Color, scale: f64) {
        asset.draw(self, rect, t, ink, scale)
    }
    fn canvas(&mut self, source: &str, rect: Rect, t: Affine, scale: f64) {
        canvas::draw(self, source, rect, t, scale)
    }
    fn clip(&mut self, t: Affine, shape: ClipShape) {
        match shape {
            ClipShape::Rect(r) => self.push_clip_layer(Fill::NonZero, t, &r),
            ClipShape::RoundedRect(r) => self.push_clip_layer(Fill::NonZero, t, &r),
        }
    }
    fn pop_clip(&mut self) {
        self.pop_layer()
    }
    fn opacity(&mut self, alpha: f32, bounds: Rect) {
        self.push_layer(
            Fill::NonZero,
            BlendMode::default(),
            alpha,
            Affine::IDENTITY,
            &bounds,
            None,
            None,
        )
    }
    fn pop_opacity(&mut self) {
        self.pop_layer()
    }
}

impl Target for PaintList {
    fn node(&mut self, id: Option<NodeId>) {
        self.node = id;
    }
    fn background(&mut self, viewport: Rect, color: Option<Color>) {
        self.viewport = viewport;
        self.clear = color;
    }
    fn cached_node(
        &mut self,
        painter: &Painter,
        node: &Node,
        item: &PaintedNode,
        scale: f64,
        t: Affine,
    ) {
        self.local_fragment = true;
        painter.paint_node(node, item, self, scale, t);
        self.local_fragment = false;
    }
    fn label(&mut self, label: &TextBlock, t: Affine, ink: Color) {
        text::draw_label(self, label.visible(), t, ink)
    }
    fn rect(&mut self, t: Affine, r: Rect, c: Color) {
        self.push(t, PaintItem::Rect(r, c))
    }
    fn rounded(&mut self, t: Affine, r: RoundedRect, c: Color) {
        self.push(t, PaintItem::RoundedRect(r, c))
    }
    fn gradient(&mut self, t: Affine, r: RoundedRect, g: (Color, Color, i32)) {
        self.push(t, PaintItem::LinearGradient(self.gradients.len()));
        self.gradients.push((r, g));
    }
    fn border(&mut self, t: Affine, shape: RoundedRect, widths: [f64; 4], colors: [Color; 4]) {
        self.push(t, PaintItem::Border(self.borders.len()));
        self.borders.push(Border {
            shape,
            widths,
            colors,
        });
    }
    fn ring(&mut self, t: Affine, shape: RoundedRect, width: f64, color: Color, inset: f64) {
        self.push(t, PaintItem::Ring(self.rings.len()));
        self.rings.push(Ring {
            shape,
            width,
            color,
            inset,
        });
    }
    fn shadow(
        &mut self,
        t: Affine,
        shape: RoundedRect,
        layer: &ShadowLayer,
        scale: f64,
        kind: BoxShadowKind,
    ) {
        self.push(t, PaintItem::BoxShadow(self.shadows.len()));
        self.shadows.push(BoxShadow {
            shape,
            kind,
            layer: ShadowLayer {
                offset: layer.offset * scale,
                blur: layer.blur * scale,
                spread: layer.spread * scale,
                ..*layer
            },
        });
    }
    fn glyph_run(
        &mut self,
        font: &FontData,
        font_size: f32,
        coords: &[i16],
        color: Color,
        t: Affine,
        glyph_transform: Option<Affine>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
    ) {
        let c = self.coords.len();
        let g = self.glyphs.len();
        self.coords.extend_from_slice(coords);
        self.glyphs.extend(glyphs);
        self.push(t, PaintItem::GlyphRun(self.runs.len()));
        self.runs.push(GlyphRun {
            font: font.clone(),
            font_size,
            pixel_snap: GlyphPixelSnap::Hinted,
            glyph_transform,
            color,
            coords: c..self.coords.len(),
            glyphs: g..self.glyphs.len(),
        });
    }
    fn line(&mut self, t: Affine, l: Line, width: f64, color: Color) {
        self.push(t, PaintItem::Line(l, width, color))
    }
    fn asset(&mut self, asset: &Asset, rect: Rect, t: Affine, ink: Color, scale: f64) {
        match asset {
            Asset::Raster(image, _) => {
                self.push(t, PaintItem::Image(self.images.len()));
                self.images.push((rect, image.clone()));
            }
            Asset::Icon(name) => {
                self.push(t, PaintItem::Vector(self.vectors.len()));
                self.vectors.push(Vector {
                    bounds: rect,
                    scale,
                    source: VectorSource::Icon(name, ink),
                });
            }
            Asset::Missing => (),
        }
    }
    fn canvas(&mut self, source: &str, bounds: Rect, t: Affine, scale: f64) {
        let mut key = DefaultHasher::new();
        source.hash(&mut key);
        let start = self.sources.len();
        self.sources.push_str(source);
        self.push(t, PaintItem::Vector(self.vectors.len()));
        self.vectors.push(Vector {
            bounds,
            scale,
            source: VectorSource::Canvas {
                source: start..self.sources.len(),
                hash: key.finish(),
            },
        });
    }
    fn clip(&mut self, t: Affine, shape: ClipShape) {
        self.push(t, PaintItem::PushClip(shape))
    }
    fn pop_clip(&mut self) {
        self.push(Affine::IDENTITY, PaintItem::PopClip)
    }
    fn opacity(&mut self, alpha: f32, bounds: Rect) {
        self.push(Affine::IDENTITY, PaintItem::PushOpacity { alpha, bounds })
    }
    fn pop_opacity(&mut self) {
        self.push(Affine::IDENTITY, PaintItem::PopOpacity)
    }
}

#[cfg(test)]
#[derive(Default, Debug, PartialEq)]
pub(super) struct PaintCensus {
    pub rects: usize,
    pub rounded: usize,
    pub gradients: usize,
    pub borders: usize,
    pub rings: usize,
    pub shadows: usize,
    pub runs: usize,
    pub glyphs: usize,
    pub lines: usize,
    pub images: usize,
    pub rect_clips: usize,
    pub rounded_clips: usize,
    pub opacity: usize,
    pub icons: usize,
    pub canvases: usize,
}
#[cfg(test)]
impl PaintList {
    pub(super) fn census(&self) -> PaintCensus {
        use PaintItem::*;
        let mut c = PaintCensus {
            glyphs: self.glyphs.len(),
            ..Default::default()
        };
        for &item in &self.items {
            match item {
                Rect(..) => c.rects += 1,
                RoundedRect(..) => c.rounded += 1,
                LinearGradient(_) => c.gradients += 1,
                Border(_) => c.borders += 1,
                Ring(_) => c.rings += 1,
                BoxShadow(_) => c.shadows += 1,
                GlyphRun(_) => c.runs += 1,
                Line(..) => c.lines += 1,
                Image(_) => c.images += 1,
                PushClip(ClipShape::Rect(_)) => c.rect_clips += 1,
                PushClip(ClipShape::RoundedRect(_)) => c.rounded_clips += 1,
                PushOpacity { .. } => c.opacity += 1,
                PopClip | PopOpacity => (),
                Vector(i) => match self.vectors[i].source {
                    VectorSource::Icon(..) => c.icons += 1,
                    VectorSource::Canvas { .. } => c.canvases += 1,
                },
            }
        }
        c
    }
}
