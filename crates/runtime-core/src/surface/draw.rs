use super::{Color, Line, Outcome, PixelFrame, Point, Rect, frame::MAX_BYTES, invalid};
use crate::PaintList;
pub use crate::app::paint::surface::TextService;
use peniko::ImageBrush;

pub(crate) enum Command {
    Rect(Rect, f64, Color),
    Line(Line, f64, Color),
    Push(Rect),
    Pop,
    Image(Rect, ImageBrush),
    Text(Box<PaintList>),
}
/// A retained display list in local content pixels.
pub struct SurfaceDraw {
    pub(crate) commands: Vec<Command>,
    pub(super) revision: u64,
    pub(super) bytes: usize,
}
impl SurfaceDraw {
    pub fn builder(revision: u64) -> SurfaceDrawBuilder {
        SurfaceDrawBuilder {
            draw: Self {
                commands: vec![],
                revision,
                bytes: 0,
            },
            depth: 0,
            glyphs: 0,
        }
    }
    pub(super) fn pixels(revision: u64, image: ImageBrush, bytes: usize) -> Self {
        let r = Rect::new(0., 0., image.image.width.into(), image.image.height.into());
        Self {
            revision,
            commands: vec![Command::Image(r, image)],
            bytes,
        }
    }
}
pub struct SurfaceDrawBuilder {
    draw: SurfaceDraw,
    depth: usize,
    glyphs: usize,
}
fn rect(r: Rect) -> Outcome<()> {
    if !r.is_finite()
        || !(r.width() > 0. && r.height() > 0.)
        || !r.width().is_finite()
        || !r.height().is_finite()
    {
        return Err(invalid("invalid surface rectangle"));
    }
    Ok(())
}
fn color(c: Color) -> Outcome<()> {
    if c.components.iter().all(|x| x.is_finite()) {
        Ok(())
    } else {
        Err(invalid("invalid surface color"))
    }
}
impl SurfaceDrawBuilder {
    fn push(&mut self, c: Command, bytes: usize) -> Outcome<()> {
        let cost = bytes + std::mem::size_of::<Command>();
        if self.draw.commands.len() >= 16384 || cost > MAX_BYTES - self.draw.bytes {
            return Err(invalid("surface draw budget exceeded"));
        }
        self.draw.commands.push(c);
        self.draw.bytes += cost;
        Ok(())
    }
    pub fn fill_rect(&mut self, r: Rect, c: Color) -> Outcome<()> {
        self.fill_rounded_rect(r, 0., c)
    }
    pub fn fill_rounded_rect(&mut self, r: Rect, radius: f64, c: Color) -> Outcome<()> {
        rect(r)?;
        color(c)?;
        if !radius.is_finite() || radius < 0. {
            return Err(invalid("invalid surface radius"));
        }
        self.push(Command::Rect(r, radius, c), 0)
    }
    pub fn line(&mut self, l: Line, width: f64, c: Color) -> Outcome<()> {
        color(c)?;
        if !l.p0.is_finite() || !l.p1.is_finite() || !width.is_finite() || width <= 0. {
            return Err(invalid("invalid surface line"));
        }
        self.push(Command::Line(l, width, c), 0)
    }
    pub fn push_clip(&mut self, r: Rect) -> Outcome<()> {
        rect(r)?;
        if self.depth >= 64 {
            return Err(invalid("surface clip limit"));
        }
        self.push(Command::Push(r), 0)?;
        self.depth += 1;
        Ok(())
    }
    pub fn pop_clip(&mut self) -> Outcome<()> {
        if self.depth == 0 {
            return Err(invalid("surface clip underflow"));
        }
        self.push(Command::Pop, 0)?;
        self.depth -= 1;
        Ok(())
    }
    pub fn image(&mut self, r: Rect, pixels: PixelFrame) -> Outcome<()> {
        rect(r)?;
        let (image, bytes) = pixels.pack(MAX_BYTES - self.draw.bytes)?;
        self.push(Command::Image(r, image), bytes)
    }
    pub fn text(
        &mut self,
        text: &mut TextService<'_>,
        at: Point,
        value: &str,
        size: f32,
        c: Color,
    ) -> Outcome<()> {
        self.run(text, at, value, size, c, false)
    }
    pub fn monospace_run(
        &mut self,
        text: &mut TextService<'_>,
        at: Point,
        value: &str,
        size: f32,
        c: Color,
    ) -> Outcome<()> {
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
    ) -> Outcome<()> {
        color(c)?;
        if !at.is_finite()
            || !(0.5..=1024.).contains(&size)
            || value.len() > 262144
            || value.chars().count() > 65536 - self.glyphs
        {
            return Err(invalid("invalid surface text"));
        }
        let (list, count, bytes) = text.shape(at, value, size, c, mono);
        if count > 65536 - self.glyphs {
            return Err(invalid("surface glyph limit"));
        }
        self.push(Command::Text(list), bytes)?;
        self.glyphs += count;
        Ok(())
    }
    pub fn finish(self) -> Outcome<SurfaceDraw> {
        if self.depth != 0 {
            return Err(invalid("unbalanced surface clips"));
        }
        Ok(self.draw)
    }
}
