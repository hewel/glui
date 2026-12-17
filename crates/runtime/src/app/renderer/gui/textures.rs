use super::wgpu::*;
use crate::app::FastMap;
use glui_runtime_core::surface::SurfaceImageMeta;
use peniko::{ImageAlphaType, ImageData};

pub(super) struct Gpu<'a> {
    pub device: &'a Device,
    pub queue: &'a Queue,
    pub layout: &'a BindGroupLayout,
    pub sampler: &'a Sampler,
    pub frame: u64,
}

pub(super) struct Surface {
    pub texture: Texture,
    pub view: TextureView,
    pub binding: BindGroup,
}

impl Gpu<'_> {
    pub fn surface(
        &self,
        width: u32,
        height: u32,
        format: TextureFormat,
        usage: TextureUsages,
    ) -> Surface {
        let texture = self.device.create_texture(&TextureDescriptor {
            label: Some("gui texture"),
            size: extent(width, height),
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: usage | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let binding = self.device.create_bind_group(&BindGroupDescriptor {
            label: Some("gui texture"),
            layout: self.layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(self.sampler),
                },
            ],
        });
        Surface {
            texture,
            view,
            binding,
        }
    }
}

fn extent(width: u32, height: u32) -> Extent3d {
    Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}
fn layout(stride: u32) -> TexelCopyBufferLayout {
    TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(stride),
        rows_per_image: None,
    }
}

// Queue writes precede the entire submission. Only when recycling storage already
// referenced this frame must a copy be ordered between two render passes instead.
pub(super) struct CopyRect {
    buffer: Buffer,
    texture: Texture,
    origin: Origin3d,
    size: Extent3d,
    stride: u32,
}
impl CopyRect {
    pub fn encode(&self, encoder: &mut CommandEncoder) {
        encoder.copy_buffer_to_texture(
            TexelCopyBufferInfo {
                buffer: &self.buffer,
                layout: layout(self.stride),
            },
            TexelCopyTextureInfo {
                origin: self.origin,
                ..self.texture.as_image_copy()
            },
            self.size,
        );
    }
}

impl Surface {
    pub fn upload(
        &self,
        gpu: &Gpu,
        [x, y, w, h]: [u32; 4],
        bytes: &[u8],
        stride: u32,
        ordered: bool,
        copies: &mut Vec<CopyRect>,
    ) {
        let origin = Origin3d { x, y, z: 0 };
        let size = extent(w, h);
        if !ordered {
            gpu.queue.write_texture(
                TexelCopyTextureInfo {
                    origin,
                    ..self.texture.as_image_copy()
                },
                bytes,
                layout(stride),
                size,
            );
            return;
        }
        let row = w * if self.texture.format() == TextureFormat::R8Unorm {
            1
        } else {
            4
        };
        let aligned = row.next_multiple_of(COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = gpu.device.create_buffer(&BufferDescriptor {
            label: Some("gui page reuse"),
            size: u64::from(aligned) * u64::from(h),
            usage: BufferUsages::COPY_SRC,
            mapped_at_creation: true,
        });
        {
            let mut dst = buffer.slice(..).get_mapped_range_mut().unwrap();
            for (i, input) in bytes.chunks(stride as usize).take(h as usize).enumerate() {
                let start = i * aligned as usize;
                dst.slice(start..start + row as usize)
                    .copy_from_slice(&input[..row as usize]);
            }
        }
        buffer.unmap();
        copies.push(CopyRect {
            buffer,
            texture: self.texture.clone(),
            origin,
            size,
            stride: aligned,
        });
    }
}

const BUDGET: u64 = 64 << 20;
const TILE: u32 = 1024;
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Identity {
    Blob(u64),
    Surface(u64, u64),
}
type ImageKey = (Identity, u32, u32);

struct ImageEntry {
    surface: Surface,
    stamp: u64,
    revision: Option<u64>,
}

#[derive(Debug, PartialEq, Eq)]
enum UploadPlan {
    None,
    Partial([u32; 4]),
    Full,
}

fn upload_plan(cached: Option<u64>, meta: SurfaceImageMeta, (w, h): (u32, u32)) -> UploadPlan {
    if cached == Some(meta.revision) {
        return UploadPlan::None;
    }
    let Some(damage) = meta.damage.filter(|d| cached == Some(d.base_revision)) else {
        return UploadPlan::Full;
    };
    let r = damage.rect;
    if r.width() <= 0. || r.height() <= 0. {
        return UploadPlan::None;
    }
    // Round outward to include every touched texel. Float-to-u32 saturates at zero.
    let x = r.x0 as u32;
    let y = r.y0 as u32;
    let right = (r.x1.ceil() as u32).min(w);
    let bottom = (r.y1.ceil() as u32).min(h);
    if x >= right || y >= bottom {
        UploadPlan::None
    } else {
        UploadPlan::Partial([x, y, right - x, bottom - y])
    }
}

#[derive(Default)]
pub(super) struct Images {
    entries: FastMap<ImageKey, ImageEntry>,
    bytes: u64,
    scratch: Vec<u8>,
    spill: Option<Surface>,
}

impl Images {
    pub fn begin(&mut self, frame: u64) {
        self.entries.retain(|&(_, w, h), entry| {
            if frame - entry.stamp <= 120 {
                return true;
            }
            self.bytes -= u64::from(w) * u64::from(h) * 4;
            false
        });
    }
    pub fn get(
        &mut self,
        gpu: &Gpu,
        image: &ImageData,
        copies: &mut Vec<CopyRect>,
    ) -> Option<&BindGroup> {
        self.cached(gpu, image, None, copies)
    }

    pub fn get_surface(
        &mut self,
        gpu: &Gpu,
        image: &ImageData,
        meta: SurfaceImageMeta,
        copies: &mut Vec<CopyRect>,
    ) -> Option<&BindGroup> {
        self.cached(gpu, image, Some(meta), copies)
    }

    fn cached(
        &mut self,
        gpu: &Gpu,
        image: &ImageData,
        meta: Option<SurfaceImageMeta>,
        copies: &mut Vec<CopyRect>,
    ) -> Option<&BindGroup> {
        let (w, h) = (image.width, image.height);
        let id = match meta {
            Some(m) => Identity::Surface(m.generation, m.epoch),
            None => Identity::Blob(image.data.id()),
        };
        let key = (id, w, h);
        let cached = self.entries.contains_key(&key);
        if !cached {
            let size = u64::from(w) * u64::from(h) * 4;
            let limit = gpu.device.limits().max_texture_dimension_2d;
            if w.max(h) > limit || size > BUDGET {
                return None;
            }
            while self.bytes + size > BUDGET || self.entries.len() >= 2048 {
                let (&old, _) = self
                    .entries
                    .iter()
                    .filter(|(_, entry)| entry.stamp != gpu.frame)
                    .min_by_key(|(_, entry)| entry.stamp)?;
                self.entries.remove(&old);
                self.bytes -= u64::from(old.1) * u64::from(old.2) * 4;
            }
            self.bytes += size;
            self.entries.insert(
                key,
                ImageEntry {
                    surface: gpu.surface(w, h, TextureFormat::Rgba8Unorm, TextureUsages::COPY_DST),
                    stamp: gpu.frame,
                    revision: None,
                },
            );
        }
        let entry = self.entries.get_mut(&key).unwrap();
        let plan = match meta {
            Some(m) => upload_plan(entry.revision, m, (w, h)),
            None if cached => UploadPlan::None,
            None => UploadPlan::Full,
        };
        let rect = match plan {
            UploadPlan::None => None,
            UploadPlan::Partial(rect) => Some(rect),
            UploadPlan::Full => Some([0, 0, w, h]),
        };
        if let Some(rect) = rect {
            upload_image(
                gpu,
                &entry.surface,
                image,
                rect,
                [rect[0], rect[1]],
                &mut self.scratch,
                cached && entry.stamp == gpu.frame,
                copies,
            );
        }
        entry.stamp = gpu.frame;
        entry.revision = meta.map(|m| m.revision);
        Some(&entry.surface.binding)
    }
    // Oversized or over-budget frames stream through one reusable page. Include
    // a neighbor at internal edges so bilinear interpolation crosses tile seams.
    pub fn stream(
        &mut self,
        gpu: &Gpu,
        image: &ImageData,
        mut draw: impl FnMut(&BindGroup, [u32; 4], [u32; 2], &mut Vec<CopyRect>),
        copies: &mut Vec<CopyRect>,
    ) {
        let surface = self.spill.get_or_insert_with(|| {
            gpu.surface(
                TILE,
                TILE,
                TextureFormat::Rgba8Unorm,
                TextureUsages::COPY_DST,
            )
        });
        let step = TILE - 2;
        for y in (0..image.height).step_by(step as usize) {
            for x in (0..image.width).step_by(step as usize) {
                let w = step.min(image.width - x);
                let h = step.min(image.height - y);
                let a = x.saturating_sub(1);
                let b = y.saturating_sub(1);
                let rect = [
                    a,
                    b,
                    (x + w + 1).min(image.width) - a,
                    (y + h + 1).min(image.height) - b,
                ];
                upload_image(
                    gpu,
                    surface,
                    image,
                    rect,
                    [0, 0],
                    &mut self.scratch,
                    true,
                    copies,
                );
                draw(&surface.binding, [x, y, w, h], [a, b], copies);
            }
        }
    }
}

fn upload_image(
    gpu: &Gpu,
    surface: &Surface,
    image: &ImageData,
    source: [u32; 4],
    destination: [u32; 2],
    scratch: &mut Vec<u8>,
    ordered: bool,
    copies: &mut Vec<CopyRect>,
) {
    image_rows(
        image,
        source,
        destination,
        scratch,
        |rect, bytes, stride| {
            surface.upload(gpu, rect, bytes, stride, ordered, copies);
        },
    );
}

fn image_rows(
    image: &ImageData,
    [x, y, w, h]: [u32; 4],
    [dx, dy]: [u32; 2],
    scratch: &mut Vec<u8>,
    mut upload: impl FnMut([u32; 4], &[u8], u32),
) {
    let stride = image.width * 4;
    let row = (w * 4) as usize;
    let offset = y as usize * stride as usize + x as usize * 4;
    let end = offset + (h - 1) as usize * stride as usize + row;
    let bytes = &image.data.data()[offset..end];
    if image.alpha_type == ImageAlphaType::AlphaPremultiplied {
        upload([dx, dy, w, h], bytes, stride);
        return;
    }
    let rows = (262144 / row).max(1);
    for start in (0..h as usize).step_by(rows) {
        let count = rows.min(h as usize - start);
        scratch.resize(row * count, 0);
        for (dst, src) in scratch
            .chunks_exact_mut(row)
            .zip(bytes[start * stride as usize..].chunks(stride as usize))
        {
            for (out, p) in dst.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                for c in 0..3 {
                    out[c] = ((u16::from(p[c]) * u16::from(p[3]) + 127) / 255) as u8;
                }
                out[3] = p[3];
            }
        }
        upload([dx, dy + start as u32, w, count as u32], scratch, w * 4);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glui_runtime_core::surface::{PixelDamage, Rect};
    use peniko::{Blob, ImageFormat};
    use std::sync::Arc;

    #[test]
    fn damage_requires_the_exact_cached_base() {
        let size = (8, 6);
        let mut meta = SurfaceImageMeta {
            generation: 1,
            epoch: 2,
            revision: 12,
            damage: Some(PixelDamage {
                base_revision: 11,
                rect: Rect::new(2.5, 1.25, 5.1, 7.),
            }),
        };
        assert_eq!(upload_plan(Some(12), meta, size), UploadPlan::None);
        assert_eq!(
            upload_plan(Some(11), meta, size),
            UploadPlan::Partial([2, 1, 4, 5])
        );
        assert_eq!(upload_plan(Some(10), meta, size), UploadPlan::Full);
        assert_eq!(upload_plan(None, meta, size), UploadPlan::Full);
        for rect in [
            Rect::new(2.5, 1., 2.5, 4.),
            Rect::new(0., 1., 2., 1.),
            Rect::new(8., 0., 9., 2.),
        ] {
            meta.damage.as_mut().unwrap().rect = rect;
            assert_eq!(upload_plan(Some(11), meta, size), UploadPlan::None);
            assert_eq!(upload_plan(None, meta, size), UploadPlan::Full);
        }
        meta.damage = None;
        assert_eq!(upload_plan(Some(11), meta, size), UploadPlan::Full);
    }

    #[test]
    fn subrect_rows_preserve_source_stride_and_destination_origin() {
        let mut data = vec![77; 4 * 4 * 3];
        data[20..28].copy_from_slice(&[100, 51, 255, 128, 4, 5, 6, 255]);
        data[36..44].copy_from_slice(&[10, 20, 30, 0, 255, 128, 64, 64]);
        let mut image = ImageData {
            data: Blob::new(Arc::new(data)),
            format: ImageFormat::Rgba8,
            alpha_type: ImageAlphaType::Alpha,
            width: 4,
            height: 3,
        };
        let rect = [1, 1, 2, 2];
        let mut scratch = Vec::new();
        let mut rows = Vec::new();
        image_rows(&image, rect, [1, 1], &mut scratch, |dst, bytes, stride| {
            assert_eq!((dst, stride), (rect, 8));
            rows.extend_from_slice(bytes);
        });
        assert_eq!(
            rows,
            [50, 26, 128, 128, 4, 5, 6, 255, 0, 0, 0, 0, 64, 32, 16, 64]
        );

        image.alpha_type = ImageAlphaType::AlphaPremultiplied;
        rows.clear();
        image_rows(&image, rect, [0, 0], &mut scratch, |dst, bytes, stride| {
            assert_eq!((dst, stride), ([0, 0, 2, 2], 16));
            for row in bytes.chunks(stride as usize) {
                rows.extend_from_slice(&row[..8]);
            }
        });
        assert_eq!(
            rows,
            [
                100, 51, 255, 128, 4, 5, 6, 255, 10, 20, 30, 0, 255, 128, 64, 64
            ]
        );
    }
}
