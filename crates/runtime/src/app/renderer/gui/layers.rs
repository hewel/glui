use super::{
    textures::{Gpu, Surface},
    wgpu::{TextureFormat, TextureUsages},
};
use crate::app::paint::list::{PaintItem, PaintList};
use kurbo::Rect;

const PIXELS: u64 = 64 * 1024 * 1024 / 4;
#[derive(Default)]
pub(super) struct Layers {
    #[cfg(test)]
    pub tile_limit: Option<u32>,
    pool: Vec<(Surface, u64)>,
    sizes: Vec<[u32; 2]>,
}
impl Layers {
    pub fn get(&self, depth: usize) -> &Surface {
        &self.pool[depth - 1].0
    }

    // Siblings can alias: the parent's composite is encoded before the next
    // sibling clears its attachment. Only the active nesting path needs space.
    pub fn plan(&mut self, gpu: &Gpu, list: &PaintList, viewport: Rect) -> u32 {
        self.sizes.clear();
        let mut depth = 0;
        for item in &list.items {
            match item {
                PaintItem::PushOpacity { bounds, .. } => {
                    if self.sizes.len() == depth {
                        self.sizes.push([1, 1]);
                    }
                    let size = &mut self.sizes[depth];
                    let r = bounds.intersect(viewport).expand();
                    size[0] = size[0].max(r.width() as u32);
                    size[1] = size[1].max(r.height() as u32);
                    depth += 1;
                }
                PaintItem::PopOpacity => depth -= 1,
                _ => {}
            }
        }
        let limit = gpu.device.limits().max_texture_dimension_2d;
        #[cfg(test)]
        let limit = self.tile_limit.unwrap_or(limit);
        let mut tile = limit;
        let mut quantum = 64;
        // If the working set exceeds the pool, replay disjoint screen tiles.
        // Pixel coordinates and clip links remain in device space throughout.
        loop {
            let dim = |v: u32| v.next_multiple_of(quantum).min(tile);
            let pixels: u64 = self
                .sizes
                .iter()
                .map(|&[w, h]| u64::from(dim(w)) * u64::from(dim(h)))
                .sum();
            if pixels <= PIXELS {
                break;
            }
            tile = (tile / 2).max(1);
            quantum = quantum.min(tile);
        }
        let mut used = 0;
        for (i, &[w, h]) in self.sizes.iter().enumerate() {
            let w = w.next_multiple_of(quantum).min(tile);
            let h = h.next_multiple_of(quantum).min(tile);
            used += u64::from(w) * u64::from(h);
            if let Some((s, stamp)) = self.pool.get_mut(i)
                && s.texture.width() == w
                && s.texture.height() == h
            {
                *stamp = gpu.frame;
                continue;
            }
            let s = gpu.surface(
                w,
                h,
                TextureFormat::Rgba8Unorm,
                TextureUsages::RENDER_ATTACHMENT,
            );
            if i == self.pool.len() {
                self.pool.push((s, gpu.frame));
            } else {
                self.pool[i] = (s, gpu.frame);
            }
        }
        for i in self.sizes.len()..self.pool.len() {
            let (s, stamp) = &self.pool[i];
            used += u64::from(s.texture.width()) * u64::from(s.texture.height());
            if used > PIXELS || gpu.frame - *stamp > 3 {
                self.pool.truncate(i);
                break;
            }
        }
        tile
    }
}
