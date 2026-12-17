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
use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash, Hasher};

#[derive(Clone, Copy)]
struct Placement {
    native_snap: bool,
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
            native_snap: aligned && !translating && !cfg!(target_vendor = "apple"),
            snap,
        }
    }

    fn split(self, p: Point) -> (Vec2, Vec2, [u8; 2]) {
        let quarter = |v: f64| (v * 4. + 0.5).floor() / 4.;
        let x = quarter(p.x);
        // Match anyrender's aligned non-Apple baseline policy. Apple and
        // transformed runs keep fractional baselines, even with a snap hint.
        let y = if !self.native_snap {
            quarter(p.y)
        } else if self.snap.snaps_baseline() {
            (p.y + 0.5).floor()
        } else {
            p.y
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

// Bound even tiny glyphs by page, so a full lookup budget always recycles
// one shelf allocator, never the entire atlas (4 mask + 2 color pages).
const SLOTS_PER_PAGE: usize = 8192;
const EMPTY_LIMIT: usize = 2048;

#[derive(Default)]
struct Shelf {
    x: u32,
    y: u32,
    height: u32,
    slots: usize,
    used: u64,
    ordered: bool,
}

impl Shelf {
    fn place(&mut self, edge: u32, w: u32, h: u32) -> Option<[u32; 4]> {
        if self.slots == SLOTS_PER_PAGE {
            return None;
        }
        let wrap = self.x + w > edge;
        let y = if wrap { self.y + self.height } else { self.y };
        if y + h > edge {
            return None;
        }
        if wrap {
            self.x = 0;
            self.y = y;
            self.height = 0;
        }
        let pos = [self.x, y, w, h];
        self.x += w;
        self.height = self.height.max(h);
        self.slots += 1;
        Some(pos)
    }

    fn reset(&mut self, index: usize, frame: u64, entries: &mut FastMap<Key, Option<Entry>>) {
        entries.retain(|_, entry| entry.is_none_or(|e| e.page != index));
        // The old dirty pixels must survive until raster flushes them before
        // the first ordered copy. Subsequent writes stay ordered until begin.
        *self = Self {
            ordered: self.used == frame,
            ..Self::default()
        };
    }
}

struct Page {
    surface: Surface,
    mask: bool,
    shelf: Shelf,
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
}

#[derive(Default)]
pub(super) struct Atlas {
    pages: Vec<Page>,
    entries: FastMap<Key, Option<Entry>>,
    empty: VecDeque<Key>,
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
    let unsnapped = if cfg!(target_vendor = "apple") {
        4
    } else {
        240
    };
    assert_eq!(count(Static, 0.), unsnapped);
    assert_eq!(count(GeneralTransform, 0.), unsnapped);
    let place = |t, motion| Placement::new(t, motion, GlyphPixelSnap::Baseline);
    let moving = place(Affine::IDENTITY, PureTranslate);
    assert_eq!(moving.snap, GlyphPixelSnap::None);
    assert_eq!(
        moving.split(Point::new(-0.06, 1.68)),
        (Vec2::new(0., 1.), Vec2::new(0., 0.75), [0, 192])
    );
    let p = Point::new(0.33, 0.61);
    for t in [Affine::rotate(0.1), Affine::scale(-1.)] {
        assert_eq!(place(t, PureTranslate).split(p).1, Vec2::new(0.25, 0.5));
    }
    let (origin, phase, _) = place(Affine::IDENTITY, Static).split(p);
    let expected = if cfg!(target_vendor = "apple") {
        Point::new(0.25, 0.5)
    } else {
        Point::new(0.25, 1.)
    };
    assert_eq!(origin + phase, expected.to_vec2());
}

#[test]
fn fractional_phases_carry_into_the_origin() {
    use MotionHint::*;
    let aligned = Placement::new(Affine::IDENTITY, Static, GlyphPixelSnap::Baseline);
    let rotated = Placement::new(Affine::rotate(0.3), GeneralTransform, GlyphPixelSnap::None);
    for (placement, bins) in [
        (
            Placement {
                native_snap: false,
                ..aligned
            },
            16,
        ),
        (
            Placement {
                native_snap: true,
                ..aligned
            },
            4,
        ),
        (rotated, 16),
    ] {
        let mut phases = std::collections::HashSet::new();
        for i in -64..64 {
            for j in -64..64 {
                let p = Point::new(f64::from(i) / 57., f64::from(j) / 61.);
                let (origin, phase, key) = placement.split(p);
                assert!(key.iter().all(|v| v % 64 == 0));
                assert_eq!(phase * 256., Vec2::new(key[0].into(), key[1].into()));
                let delta = origin + phase - p.to_vec2();
                assert!(delta.x.abs() <= 0.125);
                assert!(delta.y.abs() <= if bins == 4 { 0.5 } else { 0.125 });
                phases.insert(key);
            }
        }
        assert_eq!(phases.len(), bins);
        assert_eq!(
            placement.split(Point::new(0.9, -0.1)),
            (Vec2::new(1., 0.), Vec2::ZERO, [0, 0])
        );
    }
}

#[test]
fn empty_and_resident_pressure_reclaim_only_their_own_slots() {
    let key = |id: usize| Key {
        font: 1,
        index: 0,
        id: id as u32,
        size: 12f32.to_bits(),
        snap: GlyphPixelSnap::None,
        embolden: [0; 2],
        coords: 0,
        matrix: [0; 4],
        glyph_matrix: [0; 6],
        phase: [0; 2],
        tile: [0; 2],
    };
    let mut atlas = Atlas::default();
    let mut shelves = [Shelf::default(), Shelf::default()];
    for (page, shelf) in shelves.iter_mut().enumerate() {
        shelf.used = 10 + page as u64;
        for i in 0..SLOTS_PER_PAGE {
            let rect = shelf.place(1024, 8, 8).unwrap();
            atlas.insert(
                key(page * SLOTS_PER_PAGE + i),
                Some(Entry {
                    page,
                    rect,
                    offset: Vec2::ZERO,
                }),
            );
        }
        assert!(shelf.place(1024, 8, 8).is_none());
    }
    let empty = 2 * SLOTS_PER_PAGE;
    for i in 0..=EMPTY_LIMIT {
        atlas.insert(key(empty + i), None);
    }
    assert!(!atlas.entries.contains_key(&key(empty)));
    assert!(matches!(atlas.entries.get(&key(empty + 1)), Some(None)));
    assert_eq!(atlas.entries.len(), empty + EMPTY_LIMIT);

    shelves[0].reset(0, 11, &mut atlas.entries);
    assert!(!shelves[0].ordered);
    assert_eq!(shelves[0].place(1024, 8, 8), Some([0, 0, 8, 8]));
    assert_eq!(atlas.entries.len(), SLOTS_PER_PAGE + EMPTY_LIMIT);
    for i in 0..SLOTS_PER_PAGE {
        assert!(!atlas.entries.contains_key(&key(i)));
        let live = atlas.entries[&key(SLOTS_PER_PAGE + i)].unwrap();
        assert_eq!(live.page, 1);
        assert_eq!(
            live.rect,
            [(i % 128 * 8) as u32, (i / 128 * 8) as u32, 8, 8]
        );
    }

    shelves[1].reset(1, 11, &mut atlas.entries);
    assert!(shelves[1].ordered);
    assert_eq!(shelves[1].place(1024, 256, 256), Some([0, 0, 256, 256]));
    assert_eq!(atlas.entries.len(), EMPTY_LIMIT);
}

impl Atlas {
    fn insert(&mut self, key: Key, entry: Option<Entry>) {
        // Only empty tiles have no page to reclaim them. Expire those FIFO
        // without a second hash lookup on resident hits.
        if entry.is_none() {
            if self.empty.len() == EMPTY_LIMIT {
                self.entries.remove(&self.empty.pop_front().unwrap());
            }
            self.empty.push_back(key);
        }
        self.entries.insert(key, entry);
    }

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
            p.shelf.ordered = false;
        }
    }
    fn allocate(&mut self, gpu: &Gpu, mask: bool, w: u32, h: u32) -> (usize, [u32; 4]) {
        let (edge, format, limit) = if mask {
            (1024, TextureFormat::R8Unorm, 4)
        } else {
            (512, TextureFormat::Rgba8Unorm, 2)
        };
        let mut count = 0;
        let mut oldest = None;
        for (i, page) in self
            .pages
            .iter_mut()
            .enumerate()
            .filter(|(_, p)| p.mask == mask)
        {
            if let Some(r) = page.shelf.place(edge, w, h) {
                return (i, r);
            }
            count += 1;
            if oldest.is_none_or(|(_, frame)| page.shelf.used < frame) {
                oldest = Some((i, page.shelf.used));
            }
        }
        let index = if count < limit {
            self.pages.push(Page {
                surface: gpu.surface(edge, edge, format, TextureUsages::COPY_DST),
                mask,
                shelf: Shelf::default(),
                pixels: Vec::new(),
                dirty: None,
            });
            self.pages.len() - 1
        } else {
            let (i, _) = oldest.unwrap();
            self.pages[i].shelf.reset(i, gpu.frame, &mut self.entries);
            #[cfg(test)]
            {
                self.resets += 1;
            }
            i
        };
        // A padded tile is at most 256x256, smaller than either page size.
        (index, self.pages[index].shelf.place(edge, w, h).unwrap())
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
                        self.insert(key, e);
                        e
                    };
                    if let Some(e) = entry {
                        let page = &mut self.pages[e.page];
                        page.shelf.used = gpu.frame;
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
        if p.shelf.ordered {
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
        if p.shelf.ordered {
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
