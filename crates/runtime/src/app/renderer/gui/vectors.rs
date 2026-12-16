use super::{
    textures::{CopyRect, Gpu, Surface},
    wgpu::{BindGroup, TextureFormat, TextureUsages},
};
use crate::app::FastMap;
use crate::app::paint::list::{MotionHint, Vector, VectorSource};
use anyrender::ImageRenderer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use kurbo::{Affine, Rect, Vec2};

const TILE: u32 = 256;
// Reserve room for the ordered spill texture even when all entries are pinned.
const CAPACITY: u64 = (32 << 20) - 4 * TILE as u64 * TILE as u64;

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
enum Content {
    Icon(&'static str, [u32; 4]),
    Canvas(u64),
}

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
struct Key {
    content: Content,
    dimensions: [u64; 3],
    transform: [u64; 6],
}

fn raster_transform(transform: Affine, motion: MotionHint) -> (Vec2, Affine) {
    let [a, b, c, d, x, y] = transform.as_coeffs();
    let steps = if motion == MotionHint::PureTranslate && b == 0. && c == 0. {
        4.
    } else {
        65536.
    };
    // Round before splitting so wrap (including negative positions) moves the quad.
    let split = |x: f64| {
        let x = (x * steps).round() / steps;
        (x.floor(), x - x.floor())
    };
    let (x, px) = split(x);
    let (y, py) = split(y);
    (Vec2::new(x, y), Affine::new([a, b, c, d, px, py]))
}

struct Entry {
    source: Box<str>,
    surface: Surface,
    stamp: u64,
    bytes: u64,
}

#[derive(Default)]
pub(super) struct Vectors {
    entries: FastMap<Key, Entry>,
    pub(super) bytes: u64,
    spill: Option<Surface>,
    renderer: Option<VelloCpuImageRenderer>,
    rgba: Vec<u8>,
    #[cfg(test)]
    pub(super) rasterizations: usize,
}

impl Vectors {
    pub fn begin(&mut self, frame: u64) {
        self.entries.retain(|_, entry| {
            if frame - entry.stamp <= 120 {
                return true;
            }
            self.bytes -= entry.bytes;
            false
        });
    }

    fn make_room(&mut self, bytes: u64, frame: u64) -> bool {
        if bytes > CAPACITY {
            return false;
        }
        while self.bytes + bytes > CAPACITY || self.entries.len() >= 1024 {
            let Some((&oldest, _)) = self
                .entries
                .iter()
                .filter(|(_, entry)| entry.stamp != frame)
                .min_by_key(|(_, entry)| entry.stamp)
            else {
                return false;
            };
            self.bytes -= self.entries.remove(&oldest).unwrap().bytes;
        }
        true
    }

    fn rasterize(&mut self, vector: &Vector, sources: &str, t: Affine, rect: Rect) {
        #[cfg(test)]
        {
            self.rasterizations += 1;
        }
        let (w, h) = (rect.width() as u32, rect.height() as u32);
        let renderer = self.renderer.get_or_insert_with(|| {
            let mut renderer = VelloCpuImageRenderer::new(w, h);
            renderer.set_glyph_caching(false);
            renderer
        });
        renderer.resize(w, h);
        let local = Affine::translate(-rect.origin().to_vec2()) * t;
        renderer.render_to_vec(
            |scene| vector.draw(scene, sources, vector.bounds.size().to_rect(), local),
            &mut self.rgba,
        );
    }

    pub fn get(
        &mut self,
        gpu: &Gpu,
        vector: &Vector,
        sources: &str,
        transform: Affine,
        motion: MotionHint,
        scissor: Rect,
        copies: &mut Vec<CopyRect>,
        mut draw: impl FnMut(&BindGroup, Rect, usize),
    ) {
        let bounds = vector.bounds.size().to_rect();
        if bounds.width() <= 0. || bounds.height() <= 0. {
            return;
        }
        let (origin, t) = raster_transform(
            transform * Affine::translate(vector.bounds.origin().to_vec2()),
            motion,
        );
        // Canvas clips to content. The widest round icon stroke has radius
        // <= 1.5 in the 24-unit icon space, even at small logical sizes.
        let (content, source, pad) = match &vector.source {
            VectorSource::Icon(name, color) => (
                Content::Icon(name, color.components.map(f32::to_bits)),
                "",
                bounds.width().min(bounds.height()) / 16.,
            ),
            VectorSource::Canvas { source, hash } => {
                (Content::Canvas(*hash), &sources[source.clone()], 0.)
            }
        };
        let rect = t
            .transform_rect_bbox(bounds.inflate(pad, pad))
            .expand()
            .inflate(1., 1.);
        let screen = rect + origin;
        let visible = screen.intersect(scissor);
        if visible.width() <= 0. || visible.height() <= 0. {
            return;
        }
        let key = Key {
            content,
            dimensions: [bounds.width(), bounds.height(), vector.scale].map(f64::to_bits),
            transform: t.as_coeffs().map(f64::to_bits),
        };
        if let Some(entry) = self.entries.get_mut(&key)
            && entry.source.as_ref() == source
        {
            entry.stamp = gpu.frame;
            draw(&entry.surface.binding, screen, copies.len());
            return;
        }
        let (w, h) = (rect.width() as u32, rect.height() as u32);
        let limit = gpu
            .device
            .limits()
            .max_texture_dimension_2d
            .min(u16::MAX.into());
        // A hash collision must not replace an earlier draw's texture.
        if w.max(h) <= limit && !self.entries.contains_key(&key) {
            let bytes = u64::from(w) * u64::from(h) * 4;
            if self.make_room(bytes, gpu.frame) {
                self.rasterize(vector, sources, t, rect);
                let surface = gpu.surface(w, h, TextureFormat::Rgba8Unorm, TextureUsages::COPY_DST);
                surface.upload(gpu, [0, 0, w, h], &self.rgba, w * 4, false, copies);
                draw(&surface.binding, screen, copies.len());
                self.entries.insert(
                    key,
                    Entry {
                        source: source.into(),
                        surface,
                        stamp: gpu.frame,
                        bytes,
                    },
                );
                self.bytes += bytes;
                return;
            }
        }
        // Only visible device pixels are needed. Pixel centers sample texel
        // centers exactly, so unlike scaled images these tiles need no gutters.
        for y in (visible.y0 as u32..visible.y1 as u32).step_by(TILE as usize) {
            for x in (visible.x0 as u32..visible.x1 as u32).step_by(TILE as usize) {
                let tile = Rect::new(x.into(), y.into(), (x + TILE).into(), (y + TILE).into())
                    .intersect(visible);
                self.rasterize(vector, sources, t, tile - origin);
                let surface = self.spill.get_or_insert_with(|| {
                    gpu.surface(
                        TILE,
                        TILE,
                        TextureFormat::Rgba8Unorm,
                        TextureUsages::COPY_DST,
                    )
                });
                let w = tile.width() as u32;
                surface.upload(
                    gpu,
                    [0, 0, w, tile.height() as u32],
                    &self.rgba,
                    w * 4,
                    true,
                    copies,
                );
                draw(&surface.binding, tile, copies.len());
            }
        }
    }
}

#[test]
fn translating_vector_keys_are_bounded() {
    use MotionHint::*;
    let count = |motion, slope: f64| {
        (0..240)
            .map(|i| {
                let x = f64::from(i) / 240.;
                let (_, t) = raster_transform(Affine::translate((x, slope * x)), motion);
                t.as_coeffs().map(f64::to_bits)
            })
            .collect::<std::collections::HashSet<_>>()
            .len()
    };
    assert_eq!(count(PureTranslate, 0.), 4);
    assert_eq!(count(PureTranslate, 4.), 16);
    assert_eq!(count(Static, 0.), 240);
    assert_eq!(count(GeneralTransform, 0.), 240);
    let (origin, t) = raster_transform(Affine::translate((0.99, -1.06)), PureTranslate);
    assert_eq!(origin, Vec2::new(1., -1.));
    assert_eq!(t, Affine::IDENTITY);
    let skew = Affine::new([1., 0.1, 0., 1., 0.33, 0.66]);
    assert_eq!(
        raster_transform(skew, PureTranslate),
        raster_transform(skew, Static)
    );
}
