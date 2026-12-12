//! Sizes in shader elements, not bytes. Vello 0.12.1 reports the amount requested
//! even when a stage runs out of space. Later stages then skip their work.
use anyhow::{Result, ensure};
use vello::low_level::vello_encoding::{
    BumpAllocators, ConfigUniform, LineSoup, PathSegment, SegmentCount, Tile,
};

// vello_shaders/shader/shared/ptcl.wgsl: each screen tile owns a fixed head;
// bump.ptcl counts only the extra chunks allocated after all those heads.
const PTCL_HEAD: u32 = 64;

#[derive(Default)]
pub(super) struct Scratch {
    lines: u32,
    tiles: u32,
    crossings: u32,
    bins: u32,
    commands: u32,
    blend: u32,
}

fn reserve(capacity: &mut u32, required: u32) {
    if required > *capacity {
        *capacity = required.checked_next_power_of_two().unwrap_or(required);
    }
}

impl Scratch {
    pub(super) fn prepare(&mut self, c: &mut ConfigUniform) {
        let tiles = c.width_in_tiles * c.height_in_tiles;
        // The resolved stream includes glyph outlines. These guesses only affect
        // first-use latency; subsequent frames reuse the measured high-water marks.
        let edges = c.layout.path_tags_size().saturating_mul(2).max(1024);
        reserve(&mut self.lines, edges.min(c.lines_size));
        reserve(
            &mut self.crossings,
            edges.saturating_add(tiles).min(c.seg_counts_size),
        );
        reserve(&mut self.tiles, (tiles * 8).min(c.tiles_size));
        reserve(
            &mut self.bins,
            // A draw straddling a bin boundary on both axes covers four bins.
            c.layout.bin_data_start + c.layout.n_draw_objects.saturating_mul(4).max(256),
        );
        reserve(&mut self.commands, tiles * PTCL_HEAD);
        self.apply(c);
    }

    fn apply(&self, c: &mut ConfigUniform) {
        c.lines_size = self.lines;
        c.tiles_size = self.tiles;
        c.seg_counts_size = self.crossings;
        // Path tiling has no independent overflow flag. Each output segment
        // comes from one crossing, so allocate both arrays to the same limit.
        c.segments_size = self.crossings;
        c.binning_size = self.bins - c.layout.bin_data_start;
        c.ptcl_size = self.commands;
        // Coarse sets the same failure flag for blend spill as for PTCL.
        // A scene without spill still needs a nonempty storage binding.
        c.blend_size = self.blend.max(1);
    }

    pub(super) fn retry(&mut self, c: &mut ConfigUniform, used: BumpAllocators) -> Result<bool> {
        let bin_words = c.layout.bin_data_start.checked_add(used.binning);
        let head = c.width_in_tiles * c.height_in_tiles * PTCL_HEAD;
        let commands = head.checked_add(used.ptcl);
        let (Some(bins), Some(commands)) = (bin_words, commands) else {
            anyhow::bail!("Vello scratch offset overflow");
        };
        ensure!(
            used.segments <= used.seg_counts,
            "invalid Vello segment count"
        );
        let overflow = used.lines > self.lines
            || used.tile > self.tiles
            || used.seg_counts > self.crossings
            || bins > self.bins
            || commands > self.commands
            || used.blend > self.blend;
        ensure!(
            overflow || used.failed == 0,
            "Vello coarse stage failed: {used:?}"
        );
        if overflow {
            reserve(&mut self.lines, used.lines);
            reserve(&mut self.tiles, used.tile);
            reserve(&mut self.crossings, used.seg_counts);
            reserve(&mut self.bins, bins);
            reserve(&mut self.commands, commands);
            self.blend = self.blend.max(used.blend);
            self.apply(c);
        }
        Ok(overflow)
    }

    // Names are the buffer roles emitted by vello::low_level::Render, not
    // allocator labels. Keep the uniform and the actual bindings in lockstep.
    pub(super) fn bytes(&self, name: &str, original: u64) -> u64 {
        match name {
            "vello.lines_buf" => u64::from(self.lines) * size_of::<LineSoup>() as u64,
            "vello.tile_buf" => u64::from(self.tiles) * size_of::<Tile>() as u64,
            "vello.seg_counts_buf" => u64::from(self.crossings) * size_of::<SegmentCount>() as u64,
            "vello.segments_buf" => u64::from(self.crossings) * size_of::<PathSegment>() as u64,
            "vello.info_bin_data_buf" => u64::from(self.bins) * 4,
            "vello.ptcl_buf" => u64::from(self.commands) * 4,
            "vello.blend_spill" => u64::from(self.blend.max(1)) * 4,
            _ => original,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_exclude_static_prefixes_and_can_arrive_in_stages() -> Result<()> {
        let mut scratch = Scratch::default();
        let mut c = ConfigUniform {
            width_in_tiles: 16,
            height_in_tiles: 16,
            ..Default::default()
        };
        c.layout.bin_data_start = 200;
        scratch.prepare(&mut c);
        let mut used = BumpAllocators {
            failed: 1,
            binning: c.binning_size + 1,
            ..Default::default()
        };
        assert!(scratch.retry(&mut c, used)?);
        assert!(c.binning_size >= used.binning);
        used.ptcl = 256;
        used.seg_counts = 50_000;
        assert!(scratch.retry(&mut c, used)?);
        assert!(c.ptcl_size >= 16 * 16 * PTCL_HEAD + used.ptcl);
        assert!(c.segments_size >= used.seg_counts);
        // A deep clip stack may be the only remaining overflow. The next
        // frame must not lose the spill budget when the uniform is rebuilt.
        used.blend = 256 * 9;
        assert!(scratch.retry(&mut c, used)?);
        scratch.prepare(&mut c);
        assert!(c.blend_size >= used.blend);
        used.failed = 0;
        assert!(!scratch.retry(&mut c, used)?);
        used.failed = 1;
        assert!(scratch.retry(&mut c, used).is_err());
        Ok(())
    }
}
