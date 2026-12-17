use super::{FrameLimit, MAX_BYTES, PrepareError, Rect, SurfaceDraw, invalid};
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
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PixelDamage {
    /// Previously accepted revision that `rect` patches against.
    pub base_revision: u64,
    /// Damaged sub-rectangle in local physical pixels within `(0, 0)..(width, height)`.
    pub rect: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceImageMeta {
    pub generation: u64,
    pub epoch: u64,
    pub revision: u64,
    pub damage: Option<PixelDamage>,
}

pub struct PixelFrame {
    pub size: (u32, u32),
    pub stride: usize,
    pub rgba: Arc<[u8]>,
    pub alpha: AlphaMode,
    pub revision: u64,
    /// Optional upload hint. `rgba` must always contain the complete frame.
    pub damage: Option<PixelDamage>,
}
fn check_bytes(bytes: usize, available: usize, limit: FrameLimit) -> Result<(), PrepareError> {
    if bytes > MAX_BYTES {
        return Err(FrameLimit::FrameBytes.into());
    }
    if bytes > available {
        return Err(limit.into());
    }
    Ok(())
}
impl PixelFrame {
    pub(super) fn pack(
        self,
        available: usize,
        limit: FrameLimit,
    ) -> Result<(ImageBrush, usize, Option<PixelDamage>), PrepareError> {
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
            || self.damage.is_some_and(|damage| {
                let r = damage.rect;
                damage.base_revision >= self.revision
                    || !r.is_finite()
                    || r.x0 < 0.
                    || r.y0 < 0.
                    || r.width() < 0.
                    || r.height() < 0.
                    || r.x1 > width.into()
                    || r.y1 > height.into()
            })
        {
            return Err(err().into());
        }
        let bytes = row * height as usize;
        check_bytes(bytes, available, limit)?;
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
            self.damage,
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
        available_bytes: usize,
    ) -> Result<Accepted, PrepareError> {
        let revision = match &self {
            Self::Pixels(p) => p.revision,
            Self::Draw(d) => d.revision,
        };
        if previous.is_some_and(|v| v >= revision) {
            return Err(invalid("non-increasing surface revision").into());
        }
        let draw = match self {
            Self::Pixels(p) => {
                if p.size != size {
                    return Err(invalid("surface pixel size mismatch").into());
                }
                let (image, bytes, damage) = p.pack(available_bytes, FrameLimit::AggregateBytes)?;
                let meta = SurfaceImageMeta {
                    generation,
                    epoch,
                    revision,
                    damage: damage.filter(|d| previous == Some(d.base_revision)),
                };
                SurfaceDraw::pixels(revision, image, bytes, Some(meta))
            }
            Self::Draw(draw) => {
                check_bytes(draw.bytes, available_bytes, FrameLimit::AggregateBytes)?;
                draw
            }
        };
        Ok(Accepted {
            generation,
            epoch,
            revision,
            bytes: draw.bytes,
            draw,
        })
    }
}
