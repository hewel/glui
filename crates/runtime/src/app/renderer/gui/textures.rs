use super::wgpu::*;
use peniko::{ImageAlphaType, ImageData};
use std::collections::HashMap;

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
type ImageKey = (u64, u32, u32);
#[derive(Default)]
pub(super) struct Images {
    entries: HashMap<ImageKey, (Surface, u64)>,
    bytes: u64,
    scratch: Vec<u8>,
    spill: Option<Surface>,
}

impl Images {
    pub fn begin(&mut self, frame: u64) {
        self.entries.retain(|&(_, w, h), (_, stamp)| {
            if frame - *stamp <= 120 {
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
        let (w, h) = (image.width, image.height);
        let key = (image.data.id(), w, h);
        if !self.entries.contains_key(&key) {
            let size = u64::from(w) * u64::from(h) * 4;
            let limit = gpu.device.limits().max_texture_dimension_2d;
            if w.max(h) > limit || size > BUDGET {
                return None;
            }
            while self.bytes + size > BUDGET || self.entries.len() >= 2048 {
                let (&old, _) = self
                    .entries
                    .iter()
                    .filter(|(_, (_, stamp))| *stamp != gpu.frame)
                    .min_by_key(|(_, (_, stamp))| *stamp)?;
                self.entries.remove(&old);
                self.bytes -= u64::from(old.1) * u64::from(old.2) * 4;
            }
            let surface = gpu.surface(w, h, TextureFormat::Rgba8Unorm, TextureUsages::COPY_DST);
            upload_image(
                gpu,
                &surface,
                image,
                [0, 0, w, h],
                &mut self.scratch,
                false,
                copies,
            );
            self.entries.insert(key, (surface, gpu.frame));
            self.bytes += size;
        }
        let (surface, stamp) = self.entries.get_mut(&key).unwrap();
        *stamp = gpu.frame;
        Some(&surface.binding)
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
                upload_image(gpu, surface, image, rect, &mut self.scratch, true, copies);
                draw(&surface.binding, [x, y, w, h], [a, b], copies);
            }
        }
    }
}

fn upload_image(
    gpu: &Gpu,
    surface: &Surface,
    image: &ImageData,
    [x, y, w, h]: [u32; 4],
    scratch: &mut Vec<u8>,
    ordered: bool,
    copies: &mut Vec<CopyRect>,
) {
    let stride = image.width * 4;
    let bytes = &image.data.data()[((y * image.width + x) * 4) as usize..];
    if image.alpha_type == ImageAlphaType::AlphaPremultiplied {
        surface.upload(gpu, [0, 0, w, h], bytes, stride, ordered, copies);
        return;
    }
    let row = (w * 4) as usize;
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
        surface.upload(
            gpu,
            [0, start as u32, w, count as u32],
            scratch,
            w * 4,
            ordered,
            copies,
        );
    }
}
