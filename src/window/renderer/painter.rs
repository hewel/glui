use std::sync::Arc;

use anyrender::{
    AntiAliasing, BoxShadowKind, Filter, Glyph, GlyphPixelSnap, MaskMode, NonUniformRoundedRect,
    NormalizedCoord, PaintRef, PaintScene, RenderContext,
};
use anyrender_vello::VelloScenePainter;
use anyrender_vello_cpu::VelloCpuScenePainter;
use vello::kurbo::{Affine, Shape, Stroke, Vec2};
use vello::peniko::{BlendMode, Color, Fill, FontData, StyleRef};

// WindowRenderer needs one concrete painter type. Preserve the original shape
// (notably the CPU rect fast path) and pass glyph iterators through by value.
pub enum Painter<'a> {
    Gpu(VelloScenePainter<'static, 'a>),
    Cpu(&'a mut VelloCpuScenePainter),
}

impl RenderContext for Painter<'_> {}

macro_rules! forward {
    ($name:ident $(<$lt:lifetime>)? ($($arg:ident: $ty:ty),* $(,)?)) => {
        fn $name $(<$lt>)? (&mut self, $($arg: $ty),*) {
            match self {
                Self::Gpu(scene) => scene.$name($($arg),*),
                Self::Cpu(scene) => scene.$name($($arg),*),
            }
        }
    };
}

impl PaintScene for Painter<'_> {
    forward!(reset());
    forward!(
        push_layer(
            fill: Fill,
            blend: impl Into<BlendMode>,
            alpha: f32,
            transform: Affine,
            clip: &impl Shape,
            filter: Option<Arc<Filter>>,
            backdrop_filter: Option<Arc<Filter>>,
        )
    );
    forward!(push_clip_layer(fill: Fill, transform: Affine, clip: &impl Shape));
    forward!(push_mask_layer(fill: Fill, mode: MaskMode, transform: Affine, clip: &impl Shape));
    forward!(pop_layer());
    forward!(stroke<'a>(
        style: &Stroke, transform: Affine, brush: impl Into<PaintRef<'a>>,
        brush_transform: Option<Affine>, shape: &impl Shape, anti_aliasing: AntiAliasing,
    ));
    forward!(fill<'a>(
        style: Fill, transform: Affine, brush: impl Into<PaintRef<'a>>,
        brush_transform: Option<Affine>, shape: &impl Shape, anti_aliasing: AntiAliasing,
    ));
    forward!(
        draw_box_shadow(
            transform: Affine,
            shape: &NonUniformRoundedRect,
            offset: Vec2,
            spread: f64,
            std_dev: f64,
            color: Color,
            kind: BoxShadowKind,
        )
    );

    fn draw_glyphs<'a, 's: 'a>(
        &'s mut self,
        font: &'a FontData,
        font_size: f32,
        snap: GlyphPixelSnap,
        coords: &'a [NormalizedCoord],
        embolden: Vec2,
        style: impl Into<StyleRef<'a>>,
        brush: impl Into<PaintRef<'a>>,
        alpha: f32,
        transform: Affine,
        glyph_transform: Option<Affine>,
        glyphs: impl Iterator<Item = Glyph> + Clone,
        aa: AntiAliasing,
    ) {
        match self {
            Self::Gpu(scene) => scene.draw_glyphs(
                font,
                font_size,
                snap,
                coords,
                embolden,
                style,
                brush,
                alpha,
                transform,
                glyph_transform,
                glyphs,
                aa,
            ),
            Self::Cpu(scene) => scene.draw_glyphs(
                font,
                font_size,
                snap,
                coords,
                embolden,
                style,
                brush,
                alpha,
                transform,
                glyph_transform,
                glyphs,
                aa,
            ),
        }
    }
}
