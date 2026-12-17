use super::{
    Color, FrameLimit, Line, MAX_BYTES, MAX_CLIP_DEPTH, MAX_COMMANDS, MAX_GLYPHS, PixelFrame,
    Point, PrepareError, Rect, SurfaceImageMeta, invalid,
};
use crate::PaintList;
pub use crate::app::paint::surface::{
    CellMetrics, GridCluster, GridFont, GridFontSpec, GridStyle, TextFragment, TextService,
};
use peniko::ImageBrush;
use std::collections::HashSet;

pub(crate) enum Command {
    Rect(Rect, f64, Color),
    Line(Line, f64, Color),
    Push(Rect),
    Pop,
    Image(Rect, ImageBrush),
    Text(Box<PaintList>),
    Fragment(Point, TextFragment),
}
/// A retained display list in local content pixels.
pub struct SurfaceDraw {
    pub(crate) commands: Vec<Command>,
    // Only a standalone pixel frame owns a persistent slot, never embedded images.
    pub(crate) pixel_meta: Option<SurfaceImageMeta>,
    pub(super) revision: u64,
    pub(super) bytes: usize,
}
impl SurfaceDraw {
    pub fn builder(revision: u64) -> SurfaceDrawBuilder {
        SurfaceDrawBuilder {
            draw: Self {
                commands: vec![],
                pixel_meta: None,
                revision,
                bytes: 0,
            },
            depth: 0,
            glyphs: 0,
            fragments: HashSet::new(),
        }
    }
    pub(super) fn pixels(
        revision: u64,
        image: ImageBrush,
        bytes: usize,
        pixel_meta: Option<SurfaceImageMeta>,
    ) -> Self {
        let r = Rect::new(0., 0., image.image.width.into(), image.image.height.into());
        Self {
            revision,
            commands: vec![Command::Image(r, image)],
            pixel_meta,
            bytes,
        }
    }
}
pub struct SurfaceDrawBuilder {
    draw: SurfaceDraw,
    depth: usize,
    glyphs: usize,
    fragments: HashSet<usize>,
}
fn rect(r: Rect) -> Result<(), PrepareError> {
    if !r.is_finite()
        || !(r.width() > 0. && r.height() > 0.)
        || !r.width().is_finite()
        || !r.height().is_finite()
    {
        return Err(invalid("invalid surface rectangle").into());
    }
    Ok(())
}
fn color(c: Color) -> Result<(), PrepareError> {
    if c.components.iter().all(|x| x.is_finite()) {
        Ok(())
    } else {
        Err(invalid("invalid surface color").into())
    }
}
impl SurfaceDrawBuilder {
    pub fn commands_used(&self) -> usize {
        self.draw.commands.len()
    }
    pub fn glyphs_used(&self) -> usize {
        self.glyphs
    }
    pub fn bytes_used(&self) -> usize {
        self.draw.bytes
    }
    pub fn clip_depth(&self) -> usize {
        self.depth
    }
    pub fn remaining_commands(&self) -> usize {
        MAX_COMMANDS - self.commands_used()
    }
    pub fn remaining_glyphs(&self) -> usize {
        MAX_GLYPHS - self.glyphs_used()
    }
    /// Per-frame space; also check `PrepareContext::limits` for aggregate space.
    pub fn remaining_bytes(&self) -> usize {
        MAX_BYTES - self.bytes_used()
    }
    fn push(&mut self, c: Command, bytes: usize) -> Result<(), PrepareError> {
        let cost = bytes + std::mem::size_of::<Command>();
        if self.remaining_commands() == 0 {
            return Err(FrameLimit::Commands.into());
        }
        if cost > self.remaining_bytes() {
            return Err(FrameLimit::FrameBytes.into());
        }
        self.draw.commands.push(c);
        self.draw.bytes += cost;
        Ok(())
    }
    pub fn fill_rect(&mut self, r: Rect, c: Color) -> Result<(), PrepareError> {
        self.fill_rounded_rect(r, 0., c)
    }
    pub fn fill_rounded_rect(
        &mut self,
        r: Rect,
        radius: f64,
        c: Color,
    ) -> Result<(), PrepareError> {
        rect(r)?;
        color(c)?;
        if !radius.is_finite() || radius < 0. {
            return Err(invalid("invalid surface radius").into());
        }
        self.push(Command::Rect(r, radius, c), 0)
    }
    pub fn line(&mut self, l: Line, width: f64, c: Color) -> Result<(), PrepareError> {
        color(c)?;
        if !l.p0.is_finite() || !l.p1.is_finite() || !width.is_finite() || width <= 0. {
            return Err(invalid("invalid surface line").into());
        }
        self.push(Command::Line(l, width, c), 0)
    }
    pub fn push_clip(&mut self, r: Rect) -> Result<(), PrepareError> {
        rect(r)?;
        if self.depth >= MAX_CLIP_DEPTH {
            return Err(FrameLimit::ClipDepth.into());
        }
        self.push(Command::Push(r), 0)?;
        self.depth += 1;
        Ok(())
    }
    pub fn pop_clip(&mut self) -> Result<(), PrepareError> {
        if self.depth == 0 {
            return Err(invalid("surface clip underflow").into());
        }
        self.push(Command::Pop, 0)?;
        self.depth -= 1;
        Ok(())
    }
    pub fn image(&mut self, r: Rect, pixels: PixelFrame) -> Result<(), PrepareError> {
        rect(r)?;
        let payload = self
            .remaining_bytes()
            .saturating_sub(std::mem::size_of::<Command>());
        let (image, bytes, _) = pixels.pack(payload, FrameLimit::FrameBytes)?;
        self.push(Command::Image(r, image), bytes)
    }
    /// Place a retained row at a physical pixel origin. Shared storage counts once
    /// per draw, but each placement consumes the full glyph budget for the row.
    pub fn fragment(
        &mut self,
        origin_px: Point,
        fragment: &TextFragment,
    ) -> Result<(), PrepareError> {
        if !origin_px.is_finite() {
            return Err(invalid("invalid fragment origin").into());
        }
        if fragment.glyph_count() > self.remaining_glyphs() {
            return Err(FrameLimit::Glyphs.into());
        }
        // Accepted commands keep their allocations alive for the builder's lifetime.
        let id = fragment.identity();
        let shared = self.fragments.contains(&id);
        let bytes = if shared { 0 } else { fragment.bytes() };
        self.push(Command::Fragment(origin_px, fragment.clone()), bytes)?;
        if !shared {
            self.fragments.insert(id);
        }
        self.glyphs += fragment.glyph_count();
        Ok(())
    }
    /// Draw start-aligned text with a font size in physical pixels.
    pub fn text(
        &mut self,
        text: &mut TextService<'_>,
        at: Point,
        value: &str,
        size: f32,
        c: Color,
    ) -> Result<(), PrepareError> {
        self.run(text, at, value, size, c, false)
    }
    /// Draw start-aligned monospace text with a font size in physical pixels.
    pub fn monospace_run(
        &mut self,
        text: &mut TextService<'_>,
        at: Point,
        value: &str,
        size: f32,
        c: Color,
    ) -> Result<(), PrepareError> {
        self.run(text, at, value, size, c, true)
    }
    fn run(
        &mut self,
        text: &mut TextService<'_>,
        at: Point,
        value: &str,
        size: f32,
        c: Color,
        mono: bool,
    ) -> Result<(), PrepareError> {
        color(c)?;
        if !at.is_finite() || !(0.5..=1024.).contains(&size) {
            return Err(invalid("invalid surface text").into());
        }
        if value.len() > 4 * self.remaining_glyphs()
            || value.chars().count() > self.remaining_glyphs()
        {
            return Err(FrameLimit::Glyphs.into());
        }
        let (list, count, bytes) = text.shape(at, value, size, c, mono);
        if count > self.remaining_glyphs() {
            return Err(FrameLimit::Glyphs.into());
        }
        self.push(Command::Text(list), bytes)?;
        self.glyphs += count;
        Ok(())
    }
    pub fn finish(self) -> Result<SurfaceDraw, PrepareError> {
        if self.depth != 0 {
            return Err(invalid("unbalanced surface clips").into());
        }
        Ok(self.draw)
    }
}
