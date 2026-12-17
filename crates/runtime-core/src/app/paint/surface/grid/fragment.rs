use super::{GridFont, TextAlign, TextService, TextStyle};
use crate::{
    HostError,
    app::paint::{list::Target, text},
    surface::{Color, FrameLimit, MAX_BYTES, MAX_GLYPHS, PrepareError},
};
use anyrender::Glyph;
use kurbo::{Affine, Line, Rect, Vec2};
use parley::{BaseDirection, Layout, PositionedLayoutItem};
use peniko::FontData;
use std::{num::NonZeroU16, ops::Range, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridStyle {
    pub foreground: Color,
    /// CSS weight (typically 100..=900; default 400, bold 700).
    pub weight: u16,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
}

impl GridStyle {
    pub const fn new(foreground: Color) -> Self {
        Self {
            foreground,
            weight: 400,
            italic: false,
            underline: false,
            strikethrough: false,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct GridCluster<'a> {
    /// Zero-based column on the row.
    pub column: u32,
    /// Cell span owned by this cluster (e.g. 1 for narrow, 2 for wide).
    pub cells: NonZeroU16,
    /// Display text for this cluster, including combining marks or emoji sequences.
    pub text: &'a str,
    pub style: GridStyle,
}

/// Immutable shaped row in local physical pixels. Clones share all retained data.
#[derive(Clone)]
pub struct TextFragment(Arc<FragmentData>);

struct FragmentData {
    glyphs: Box<[Glyph]>,
    runs: Box<[FragmentRun]>,
    coords: Box<[i16]>,
    decorations: Box<[DecorationLine]>,
    font_epoch: u64,
    scale_factor: f32,
    bytes: usize,
}

struct FragmentRun {
    font: FontData,
    font_size: f32,
    coords: Range<usize>,
    embolden: Vec2,
    color: Color,
    glyph_transform: Option<Affine>,
    glyphs: Range<usize>,
}

struct DecorationLine {
    line: Line,
    width: f64,
    color: Color,
}

impl TextFragment {
    pub fn glyph_count(&self) -> usize {
        self.0.glyphs.len()
    }

    /// Retained byte charge, excluding placement commands.
    pub fn bytes(&self) -> usize {
        self.0.bytes
    }

    pub fn font_epoch(&self) -> u64 {
        self.0.font_epoch
    }

    pub fn scale_factor(&self) -> f32 {
        self.0.scale_factor
    }

    pub fn is_current(&self, text: &TextService<'_>) -> bool {
        self.font_epoch() == text.font_epoch() && self.scale_factor() == text.scale_factor()
    }

    pub(crate) fn identity(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }

    pub(in crate::app::paint::surface) fn replay(&self, target: &mut impl Target, t: Affine) {
        for run in &self.0.runs {
            target.glyph_run(
                &run.font,
                run.font_size,
                &self.0.coords[run.coords.clone()],
                run.embolden,
                run.color,
                t,
                run.glyph_transform,
                self.0.glyphs[run.glyphs.clone()].iter().copied(),
            );
        }
        for bar in &self.0.decorations {
            let top = bar.line.p0.y - bar.width * 0.5;
            target.rect(
                t,
                Rect::new(bar.line.p0.x, top, bar.line.p1.x, top + bar.width),
                bar.color,
            );
        }
    }
}

impl TextService<'_> {
    /// Shape independent clusters at explicit columns on one fixed baseline.
    /// Supply clusters in column order to merge adjacent decoration spans.
    pub fn grid_line(
        &mut self,
        font: &GridFont,
        clusters: &[GridCluster<'_>],
    ) -> Result<TextFragment, PrepareError> {
        if !font.is_current(self) {
            return Err(HostError::InvalidRequest("stale grid font".into()).into());
        }
        if clusters.len() > MAX_GLYPHS {
            return Err(FrameLimit::Glyphs.into());
        }
        let mut remaining = MAX_GLYPHS;
        for cluster in clusters {
            if cluster.text.len() > remaining * 4 {
                return Err(FrameLimit::Glyphs.into());
            }
            remaining = remaining
                .checked_sub(cluster.text.chars().count())
                .ok_or(FrameLimit::Glyphs)?;
            if !cluster
                .style
                .foreground
                .components
                .iter()
                .all(|v| v.is_finite())
                || !(1..=1000).contains(&cluster.style.weight)
                || cluster.text.contains(['\n', '\r'])
            {
                return Err(HostError::InvalidRequest("invalid grid cluster".into()).into());
            }
        }

        let m = font.metrics();
        let mut layout = Layout::default();
        let mut glyphs = Vec::new();
        let mut runs: Vec<FragmentRun> = Vec::new();
        let mut coords = Vec::new();
        let mut decorations: Vec<DecorationLine> = Vec::new();
        let mut last_bar: [Option<usize>; 2] = [None; 2];
        for cluster in clusters {
            let style = cluster.style;
            let color = style.foreground;
            for (slot, (enabled, center, thickness)) in last_bar.iter_mut().zip([
                (style.underline, m.underline_y_px, m.underline_width_px),
                (style.strikethrough, m.strike_y_px, m.strike_width_px),
            ]) {
                if !enabled {
                    continue;
                }
                let end = cluster
                    .column
                    .saturating_add(u32::from(cluster.cells.get()));
                let x0 = f64::from(cluster.column) * f64::from(m.width_px);
                let x1 = f64::from(end) * f64::from(m.width_px);
                // Each slot has a fixed center and thickness for the entire row.
                if let Some(i) = *slot
                    && decorations[i].line.p1.x == x0
                    && decorations[i].color == color
                {
                    decorations[i].line.p1.x = x1;
                } else {
                    let y = f64::from(center);
                    *slot = Some(decorations.len());
                    decorations.push(DecorationLine {
                        line: Line::new((x0, y), (x1, y)),
                        width: f64::from(thickness),
                        color,
                    });
                }
            }
            if cluster.text.chars().all(char::is_whitespace) {
                continue;
            }
            self.shaper.shape_with_families(
                &mut layout,
                cluster.text,
                TextStyle {
                    size: font.logical_size,
                    weight: f32::from(style.weight),
                    italic: style.italic,
                    align: TextAlign::Start,
                    base_direction: BaseDirection::Ltr,
                    ..Default::default()
                },
                font.scale_factor(),
                None,
                &[],
                &font.families,
            );
            layout.break_all_lines(None);
            let origin_x = cluster.column as f32 * m.width_px;
            for item in layout.lines().flat_map(|line| line.items()) {
                let PositionedLayoutItem::GlyphRun(positioned) = item else {
                    continue;
                };
                let start = glyphs.len();
                for glyph in positioned.positioned_glyphs() {
                    if glyphs.len() == MAX_GLYPHS {
                        return Err(FrameLimit::Glyphs.into());
                    }
                    glyphs.push(Glyph {
                        id: glyph.id.into(),
                        x: origin_x + glyph.x,
                        y: glyph.y - positioned.baseline() + m.baseline_px,
                    });
                }
                if start == glyphs.len() {
                    continue;
                }
                let run = positioned.run();
                let face = run.font();
                let size = run.font_size();
                let embolden = text::glyph_embolden(size, color, run.synthesis().embolden());
                let glyph_transform = run
                    .synthesis()
                    .skew()
                    .map(|angle| Affine::skew(-f64::from(angle.to_radians().tan()), 0.0));
                let axes: &[i16] = bytemuck::cast_slice(run.normalized_coords());
                if let Some(prev) = runs.last_mut()
                    && prev.font.data.id() == face.data.id()
                    && prev.font.index == face.index
                    && prev.font_size.to_bits() == size.to_bits()
                    && prev.embolden == embolden
                    && prev.color == color
                    && prev.glyph_transform == glyph_transform
                    && &coords[prev.coords.clone()] == axes
                {
                    prev.glyphs.end = glyphs.len();
                    continue;
                }
                let axis_start = coords.len();
                coords.extend_from_slice(axes);
                runs.push(FragmentRun {
                    font: face.clone(),
                    font_size: size,
                    coords: axis_start..coords.len(),
                    embolden,
                    color,
                    glyph_transform,
                    glyphs: start..glyphs.len(),
                });
            }
        }
        let bytes = size_of::<FragmentData>()
            + size_of_val(glyphs.as_slice())
            + size_of_val(runs.as_slice())
            + size_of_val(coords.as_slice())
            + size_of_val(decorations.as_slice());
        if bytes > MAX_BYTES {
            return Err(FrameLimit::FrameBytes.into());
        }
        Ok(TextFragment(Arc::new(FragmentData {
            glyphs: glyphs.into_boxed_slice(),
            runs: runs.into_boxed_slice(),
            coords: coords.into_boxed_slice(),
            decorations: decorations.into_boxed_slice(),
            font_epoch: font.font_epoch(),
            scale_factor: font.scale_factor(),
            bytes,
        })))
    }
}
