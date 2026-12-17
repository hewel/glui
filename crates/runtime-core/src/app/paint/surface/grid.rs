use super::{TextAlign, TextService, TextStyle};
use crate::{HostError, Outcome};
use parley::{FontFamilyName, Layout, layout::FontMetrics};
use std::sync::Arc;

mod fragment;
pub use fragment::{GridCluster, GridStyle, TextFragment};

/// Logical inputs for a fixed-cell surface font.
#[derive(Clone, Copy, Debug)]
pub struct GridFontSpec<'a> {
    /// Ordered system/registered names or `asset:...` entries. Defaults to `monospace`.
    pub families: &'a [&'a str],
    /// Logical pixels (0.5..=1024). Optical sizing stays logical at every scale.
    pub size: f32,
    /// Multiplier of the resolved font's natural line box (0.5..=8).
    pub line_height: f32,
}

impl Default for GridFontSpec<'_> {
    fn default() -> Self {
        Self {
            families: &["monospace"],
            size: 14.0,
            line_height: 1.0,
        }
    }
}

/// Cell geometry in physical surface pixels. Vertical offsets are from the cell top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CellMetrics {
    /// Integer cell width, at least one pixel.
    pub width_px: f32,
    /// Integer cell height, at least one pixel.
    pub height_px: f32,
    /// Integer baseline offset.
    pub baseline_px: f32,
    /// Underline center.
    pub underline_y_px: f32,
    /// Underline thickness, at least one pixel.
    pub underline_width_px: f32,
    /// Strikethrough center.
    pub strike_y_px: f32,
    /// Strikethrough thickness, at least one pixel.
    pub strike_width_px: f32,
    /// Surface scale at resolution time.
    pub scale_factor: f32,
}

/// A resolved stack and cell geometry. Check [`Self::is_current`] before reuse.
#[derive(Clone, Debug, PartialEq)]
pub struct GridFont {
    families: Arc<[FontFamilyName<'static>]>,
    logical_size: f32,
    line_height: f32,
    font_epoch: u64,
    metrics: CellMetrics,
}

impl GridFont {
    pub fn metrics(&self) -> CellMetrics {
        self.metrics
    }

    pub fn logical_size(&self) -> f32 {
        self.logical_size
    }

    pub fn scale_factor(&self) -> f32 {
        self.metrics.scale_factor
    }

    pub fn font_epoch(&self) -> u64 {
        self.font_epoch
    }

    /// Whether the font collection and surface scale still match this grid.
    pub fn is_current(&self, text: &TextService<'_>) -> bool {
        self.font_epoch == text.font_epoch() && self.scale_factor() == text.scale_factor()
    }
}

impl TextService<'_> {
    /// Resolve a grid using the advance of `0` and the primary run's line metrics.
    /// Accepts up to 64 nonempty family names of at most 256 bytes each.
    pub fn resolve_grid(&mut self, spec: GridFontSpec<'_>) -> Outcome<GridFont> {
        let scale_factor = self.scale_factor();
        let em = spec.size * scale_factor;
        if !(0.5..=1024.0).contains(&spec.size) || !(0.5..=8.0).contains(&spec.line_height) {
            return Err(HostError::InvalidRequest(
                "invalid grid size or line height".into(),
            ));
        }
        if !scale_factor.is_finite() || scale_factor <= 0.0 || !em.is_finite() {
            return Err(HostError::InvalidRequest("invalid grid scale".into()));
        }
        if spec.families.len() > 64
            || spec.families.iter().any(|name| {
                !(1..=256).contains(&name.trim().len()) || name.contains(char::is_control)
            })
        {
            return Err(HostError::InvalidRequest(
                "invalid grid font families".into(),
            ));
        }

        let families = self.shaper.grid_families(spec.families);
        let mut layout = Layout::default();
        self.shaper.shape_with_families(
            &mut layout,
            "0",
            TextStyle {
                size: spec.size,
                align: TextAlign::Start,
                ..Default::default()
            },
            scale_factor,
            None,
            &[],
            &families,
        );
        layout.break_all_lines(None);
        let (advance, font) = layout
            .lines()
            .flat_map(|line| line.runs())
            .next()
            .and_then(|run| {
                let glyph = run.clusters().next()?.glyphs().next()?;
                (glyph.id != 0 && glyph.advance > 0.0).then(|| (glyph.advance, *run.font_metrics()))
            })
            .unwrap_or_else(|| (em * 0.6, FontMetrics::fallback(em)));
        let body = font.ascent + font.descent;
        let natural = (body + font.leading.max(0.0)).max(em);
        let height_px = (natural * spec.line_height).round().max(1.0);
        let baseline_px = (font.ascent + (height_px - body) * 0.5)
            .round()
            .clamp(1.0, height_px);
        let underline_width_px = font.underline_size.round().max(1.0);
        let strike_width_px = font.strikethrough_size.round().max(1.0);
        Ok(GridFont {
            families: families.into(),
            logical_size: spec.size,
            line_height: spec.line_height,
            font_epoch: self.font_epoch(),
            metrics: CellMetrics {
                width_px: advance.round().max(1.0),
                height_px,
                baseline_px,
                underline_y_px: (baseline_px - font.underline_offset).round()
                    + underline_width_px * 0.5,
                underline_width_px,
                strike_y_px: (baseline_px - font.strikethrough_offset).round()
                    + strike_width_px * 0.5,
                strike_width_px,
                scale_factor,
            },
        })
    }
}

#[cfg(test)]
mod tests;
