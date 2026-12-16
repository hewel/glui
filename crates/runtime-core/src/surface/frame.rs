use super::{Outcome, Rect, SurfaceDraw, invalid};
use peniko::{Blob, ImageAlphaType, ImageBrush, ImageData, ImageFormat};
use std::sync::Arc;
#[cfg(test)]
mod tests;

pub enum SurfaceFrame {
    Pixels(PixelFrame),
    Draw(SurfaceDraw),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlphaMode {
    Straight,
    Premultiplied,
}
pub struct PixelFrame {
    pub size: (u32, u32),
    pub stride: usize,
    pub rgba: Arc<[u8]>,
    pub alpha: AlphaMode,
    pub revision: u64,
    pub damage: Option<Rect>,
}
pub(super) const MAX_BYTES: usize = 64 << 20;
impl PixelFrame {
    pub(super) fn pack(self, limit: usize) -> Outcome<(ImageBrush, usize)> {
        let (width, height) = self.size;
        let err = || invalid("invalid surface pixel buffer");
        let row = (width as usize).checked_mul(4).ok_or_else(err)?;
        let len = self.stride.checked_mul(height as usize).ok_or_else(err)?;
        if width == 0
            || height == 0
            || width > 16384
            || height > 16384
            || self.stride < row
            || len != self.rgba.len()
            || len > limit
            || self.damage.is_some_and(|r| {
                !r.is_finite()
                    || r.x0 < 0.
                    || r.y0 < 0.
                    || r.width() < 0.
                    || r.height() < 0.
                    || r.x1 > width.into()
                    || r.y1 > height.into()
            })
        {
            return Err(err());
        }
        let bytes = row * height as usize;
        let data = if self.stride == row {
            Blob::new(Arc::new(self.rgba))
        } else {
            let mut packed = Vec::with_capacity(bytes);
            for src in self.rgba.chunks_exact(self.stride) {
                packed.extend_from_slice(&src[..row])
            }
            Blob::new(Arc::new(packed))
        };
        let alpha_type = match self.alpha {
            AlphaMode::Straight => ImageAlphaType::Alpha,
            AlphaMode::Premultiplied => ImageAlphaType::AlphaPremultiplied,
        };
        Ok((
            ImageBrush::new(ImageData {
                data,
                format: ImageFormat::Rgba8,
                alpha_type,
                width,
                height,
            }),
            bytes,
        ))
    }
}
pub(crate) struct Accepted {
    pub generation: u64,
    pub epoch: u64,
    pub revision: u64,
    pub bytes: usize,
    pub draw: SurfaceDraw,
}
impl SurfaceFrame {
    pub(crate) fn accept(
        self,
        generation: u64,
        epoch: u64,
        size: (u32, u32),
        previous: Option<u64>,
        limit: usize,
    ) -> Outcome<Accepted> {
        let revision = match &self {
            Self::Pixels(p) => p.revision,
            Self::Draw(d) => d.revision,
        };
        if previous.is_some_and(|v| v >= revision) {
            return Err(invalid("non-increasing surface revision"));
        }
        let draw = match self {
            Self::Pixels(p) => {
                if p.size != size {
                    return Err(invalid("surface pixel size mismatch"));
                }
                let (image, bytes) = p.pack(limit.min(MAX_BYTES))?;
                SurfaceDraw::pixels(revision, image, bytes)
            }
            Self::Draw(draw) => draw,
        };
        if draw.bytes > limit {
            return Err(invalid("surface frame budget exceeded"));
        }
        Ok(Accepted {
            generation,
            epoch,
            revision,
            bytes: draw.bytes,
            draw,
        })
    }
}
