use super::{
    textures::{CopyRect, Gpu, Surface},
    wgpu::{BindGroup, TextureFormat, TextureUsages},
};
use crate::app::FastMap;
use crate::app::paint::list::MotionHint;
use anyrender::{Glyph, GlyphPixelSnap, ImageRenderer, PaintScene, recording::GlyphRunCommand};
use anyrender_vello_cpu::VelloCpuImageRenderer;
use kurbo::{Affine, Point, Rect, Vec2};
use peniko::{Color, Fill};
use std::hash::{DefaultHasher, Hash, Hasher};

#[derive(Clone, Copy)]
struct Placement {
    aligned: bool,
    translating: bool,
    snap: GlyphPixelSnap,
}

impl Placement {
    fn new(transform: Affine, motion: MotionHint, snap: GlyphPixelSnap) -> Self {
        let [a, b, c, ..] = transform.as_coeffs();
        let aligned = b == 0. && c == 0. && a > 0.;
        let translating = aligned && motion == MotionHint::PureTranslate;
        // Do not let the rasterizer round the quarter-pixel baseline a second time.
        let snap = if translating {
            GlyphPixelSnap::None
        } else {
            snap
        };
        Self {
            aligned,
            translating,
            snap,
        }
    }

    fn split(self, p: Point) -> (Vec2, Vec2, [u8; 2]) {
        let quarter = |v: f64| (v * 4. + 0.5).floor() / 4.;
        let (x, y) = if self.translating {
            (quarter(p.x), quarter(p.y))
        } else if self.aligned && !cfg!(target_vendor = "apple") {
            // anyrender snaps x independently of baseline hinting.
            let y = if self.snap.snaps_baseline() {
                (p.y + 0.5).floor()
            } else {
                p.y
            };
            (quarter(p.x), y)
        } else {
            (p.x, p.y)
        };
        let origin = Vec2::new(x.floor(), y.floor());
        let phase = Vec2::new(x, y) - origin;
        (origin, phase, [phase.x, phase.y].map(|v| (v * 256.) as u8))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Key {
    font: u64,
    index: u32,
    id: u32,
    size: u32,
    snap: GlyphPixelSnap,
    embolden: [u32; 2],
    coords: u64,
    matrix: [u32; 4],
    glyph_matrix: [u32; 6],
    phase: [u8; 2],
    tile: [i32; 2],
}
#[derive(Clone, Copy)]
struct Entry {
    page: usize,
    rect: [u32; 4],
    offset: Vec2,
}
struct Page {
    surface: Surface,
    mask: bool,
    x: u32,
    y: u32,
    height: u32,
    used: u64,
    ordered: bool,
    pixels: Vec<u8>,
    dirty: Option<[u32; 4]>,
}
impl Page {
    fn stride(&self) -> u32 {
        self.surface.texture.width() * if self.mask { 1 } else { 4 }
    }

    fn flush(&mut self, gpu: &Gpu, copies: &mut Vec<CopyRect>) -> u32 {
        let Some([x, y, right, bottom]) = self.dirty.take() else {
            return 0;
        };
        let stride = self.stride();
        let offset = y * stride + x * if self.mask { 1 } else { 4 };
        self.surface.upload(
            gpu,
            [x, y, right - x, bottom - y],
            &self.pixels[offset as usize..],
            stride,
            false,
            copies,
        );
        1
    }

    fn place(&mut self, w: u32, h: u32) -> Option<[u32; 4]> {
        let edge = self.surface.texture.width();
        if self.x + w > edge {
            self.y += self.height;
            self.x = 0;
            self.height = 0;
        }
        if self.y + h > edge {
            return None;
        }
        let pos = [self.x, self.y, w, h];
        self.x += w;
        self.height = self.height.max(h);
        Some(pos)
    }
}

#[derive(Default)]
pub(super) struct Atlas {
    pages: Vec<Page>,
    entries: FastMap<Key, Option<Entry>>,
    pub uploads: u32,
    #[cfg(test)]
    pub per_glyph: bool,
    renderer: Option<VelloCpuImageRenderer>,
    rgba: Vec<u8>,
    #[cfg(test)]
    pub resets: usize,
}

#[test]
fn translating_glyph_keys_are_bounded() {
    use MotionHint::*;
    let count = |motion, slope: f64| {
        let placement = Placement::new(Affine::IDENTITY, motion, GlyphPixelSnap::None);
        (0..240)
            .map(|i| {
                let y = f64::from(i) / 240.;
                placement.split(Point::new(slope * y, y)).2
            })
            .collect::<std::collections::HashSet<_>>()
            .len()
    };
    assert_eq!(count(PureTranslate, 0.), 4);
    assert_eq!(count(PureTranslate, 4.), 16);
    assert_eq!(count(Static, 0.), 240);
    assert_eq!(count(GeneralTransform, 0.), 240);
    let place = |t, motion| Placement::new(t, motion, GlyphPixelSnap::Baseline);
    let moving = place(Affine::IDENTITY, PureTranslate);
    assert_eq!(moving.snap, GlyphPixelSnap::None);
    assert_eq!(
        moving.split(Point::new(-0.06, 1.68)),
        (Vec2::new(0., 1.), Vec2::new(0., 0.75), [0, 192])
    );
    let p = Point::new(0.33, 0.61);
    for t in [Affine::rotate(0.1), Affine::scale(-1.)] {
        assert_eq!(place(t, PureTranslate).split(p).1, p.to_vec2());
    }
    let (origin, phase, _) = place(Affine::IDENTITY, Static).split(p);
    let expected = if cfg!(target_vendor = "apple") {
        p
    } else {
        Point::new(0.25, 1.)
    };
    assert_eq!(origin + phase, expected.to_vec2());
}

impl Atlas {
    #[cfg(test)]
    pub fn bytes(&self, mask: bool) -> usize {
        self.pages.iter().filter(|p| p.mask == mask).count() << 20
    }
    pub fn flush(&mut self, gpu: &Gpu, copies: &mut Vec<CopyRect>) {
        for page in &mut self.pages {
            self.uploads += page.flush(gpu, copies);
        }
    }
    pub fn begin(&mut self) {
        self.uploads = 0;
        for p in &mut self.pages {
            p.ordered = false;
        }
    }
    fn allocate(&mut self, gpu: &Gpu, mask: bool, w: u32, h: u32) -> (usize, [u32; 4]) {
        let mut count = 0;
        let mut oldest = None;
        for (i, page) in self
            .pages
            .iter_mut()
            .enumerate()
            .filter(|(_, p)| p.mask == mask)
        {
            if let Some(r) = page.place(w, h) {
                return (i, r);
            }
            count += 1;
            if oldest.is_none_or(|(_, frame)| page.used < frame) {
                oldest = Some((i, page.used));
            }
        }
        let index = if count < if mask { 4 } else { 2 } {
            let (edge, format) = if mask {
                (1024, TextureFormat::R8Unorm)
            } else {
                (512, TextureFormat::Rgba8Unorm)
            };
            self.pages.push(Page {
                surface: gpu.surface(edge, edge, format, TextureUsages::COPY_DST),
                mask,
                x: 0,
                y: 0,
                height: 0,
                used: 0,
                ordered: false,
                pixels: Vec::new(),
                dirty: None,
            });
            self.pages.len() - 1
        } else {
            let (i, stamp) = oldest.unwrap();
            self.entries
                .retain(|_, entry| entry.is_none_or(|e| e.page != i));
            let p = &mut self.pages[i];
            p.x = 0;
            p.y = 0;
            p.height = 0;
            p.ordered = stamp == gpu.frame;
            #[cfg(test)]
            {
                self.resets += 1;
            }
            i
        };
        (index, self.pages[index].place(w, h).unwrap())
    }

    pub fn run(
        &mut self,
        gpu: &Gpu,
        run: &GlyphRunCommand,
        motion: MotionHint,
        scissor: Rect,
        copies: &mut Vec<CopyRect>,
        mut draw: impl FnMut(&BindGroup, Rect, Vec2, bool, usize),
    ) {
        let coords = if run.normalized_coords.is_empty() {
            0
        } else {
            let mut hash = DefaultHasher::new();
            run.normalized_coords.hash(&mut hash);
            hash.finish()
        };
        let [a, b, c, d, _, _] = run.transform.as_coeffs();
        let linear = Affine::new([a, b, c, d, 0., 0.]);
        let skew = run.glyph_transform.unwrap_or_default();
        let placement = Placement::new(linear, motion, run.pixel_snap);
        let mut key = Key {
            font: run.font_data.data.id(),
            index: run.font_data.index,
            id: 0,
            size: run.font_size.to_bits(),
            snap: placement.snap,
            embolden: [run.embolden.x as f32, run.embolden.y as f32].map(f32::to_bits),
            coords,
            matrix: [a, b, c, d].map(|v| (v as f32).to_bits()),
            glyph_matrix: skew.as_coeffs().map(|v| (v as f32).to_bits()),
            phase: [0; 2],
            tile: [0; 2],
        };
        let em = f64::from(run.font_size);
        let pad_x = 3. + run.embolden.x.abs();
        let pad_y = 3. + run.embolden.y.abs();
        let bounds = (linear * skew)
            .transform_rect_bbox(Rect::new(-em, -1.6 * em, 2. * em, em))
            .inflate(pad_x, pad_y)
            .expand();
        for g in &run.glyphs {
            let p = run.transform * Point::new(g.x.into(), g.y.into());
            let (origin, phase, phase_key) = placement.split(p);
            key.id = g.id;
            key.phase = phase_key;
            let visible = bounds.intersect(scissor - origin);
            if visible.is_zero_area() {
                continue;
            }
            // Large transforms are rasterized in visible tiles, never by growing
            // the scratch renderer to the size of the viewport.
            const STEP: i32 = 254;
            let start = |lo: f64, v: f64| lo as i32 + ((v - lo) as i32 / STEP) * STEP;
            for ty in
                (start(bounds.y0, visible.y0)..visible.y1.ceil() as i32).step_by(STEP as usize)
            {
                for tx in
                    (start(bounds.x0, visible.x0)..visible.x1.ceil() as i32).step_by(STEP as usize)
                {
                    key.tile = [tx, ty];
                    let entry = if let Some(e) = self.entries.get(&key) {
                        *e
                    } else {
                        let tile =
                            Rect::new(tx.into(), ty.into(), (tx + STEP).into(), (ty + STEP).into())
                                .intersect(bounds);
                        let e = self.raster(gpu, run, &key, linear, phase, tile, copies);
                        if self.entries.len() >= 8192 {
                            self.entries.clear();
                        }
                        self.entries.insert(key, e);
                        e
                    };
                    if let Some(e) = entry {
                        let page = &mut self.pages[e.page];
                        page.used = gpu.frame;
                        let [u, v, w, h] = e.rect;
                        let rect = Rect::from_origin_size(
                            (e.offset + origin).to_point(),
                            (f64::from(w - 2), f64::from(h - 2)),
                        );
                        draw(
                            &page.surface.binding,
                            rect,
                            Vec2::new((u + 1).into(), (v + 1).into()) - rect.origin().to_vec2(),
                            page.mask,
                            copies.len(),
                        );
                    }
                }
            }
        }
    }

    fn raster(
        &mut self,
        gpu: &Gpu,
        run: &GlyphRunCommand,
        key: &Key,
        linear: Affine,
        phase: Vec2,
        tile: Rect,
        copies: &mut Vec<CopyRect>,
    ) -> Option<Entry> {
        let (w, h) = (tile.width() as u32, tile.height() as u32);
        let renderer = self.renderer.get_or_insert_with(|| {
            let mut r = VelloCpuImageRenderer::new(w, h);
            r.set_glyph_caching(false);
            r
        });
        renderer.resize(w, h);
        let transform = Affine::translate(phase - tile.origin().to_vec2()) * linear;
        renderer.render_to_vec(
            |target| {
                target.draw_glyphs(
                    &run.font_data,
                    run.font_size,
                    key.snap,
                    &run.normalized_coords,
                    run.embolden,
                    Fill::NonZero,
                    Color::WHITE,
                    1.,
                    transform,
                    run.glyph_transform,
                    std::iter::once(Glyph {
                        id: key.id,
                        x: 0.,
                        y: 0.,
                    }),
                    run.anti_aliasing,
                )
            },
            &mut self.rgba,
        );
        let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
        let mut mask = true;
        for (i, p) in self.rgba.chunks_exact(4).enumerate() {
            if p[3] == 0 {
                continue;
            }
            mask &= p[..3] == [p[3]; 3];
            let (x, y) = (i as u32 % w, i as u32 / w);
            left = left.min(x);
            top = top.min(y);
            right = right.max(x + 1);
            bottom = bottom.max(y + 1);
        }
        if right == 0 {
            return None;
        }
        let width = right - left + 2;
        let height = bottom - top + 2;
        let (page, rect) = self.allocate(gpu, mask, width, height);
        let p = &mut self.pages[page];
        // Preserve the pre-eviction pixels for draws before the first ordered
        // copy. Keep the mirror current even for copies: a later frame's dirty
        // rectangle can span occupied space between two shelves.
        if p.ordered {
            self.uploads += p.flush(gpu, copies);
        }
        let [x, y, ..] = rect;
        let channels = if mask { 1 } else { 4 };
        let stride = p.stride();
        let offset = (y * stride + x * channels) as usize;
        let len = ((y + height) * stride) as usize;
        if len > p.pixels.len() {
            p.pixels.resize(len.next_power_of_two(), 0);
        }
        let rows = p.pixels[offset..]
            .chunks_mut(stride as usize)
            .take(height as usize);
        for (i, row) in rows.enumerate() {
            let row = &mut row[..(width * channels) as usize];
            if i == 0 || i == height as usize - 1 {
                row.fill(0);
                continue;
            }
            let y = top + i as u32 - 1;
            let src = &self.rgba[((y * w + left) * 4) as usize..((y * w + right) * 4) as usize];
            row[..channels as usize].fill(0);
            row[((width - 1) * channels) as usize..].fill(0);
            let dst = &mut row[channels as usize..((width - 1) * channels) as usize];
            if mask {
                for (out, p) in dst.iter_mut().zip(src.chunks_exact(4)) {
                    *out = p[3];
                }
            } else {
                dst.copy_from_slice(src);
            }
        }
        if p.ordered {
            p.surface
                .upload(gpu, rect, &p.pixels[offset..], stride, true, copies);
            self.uploads += 1;
        } else {
            let [l, t, r, b] = p.dirty.unwrap_or([x, y, 0, 0]);
            p.dirty = Some([l.min(x), t.min(y), r.max(x + width), b.max(y + height)]);
            #[cfg(test)]
            if self.per_glyph {
                self.uploads += p.flush(gpu, copies);
            }
        }
        Some(Entry {
            page,
            rect,
            offset: tile.origin().to_vec2() + Vec2::new(left.into(), top.into()),
        })
    }
}
