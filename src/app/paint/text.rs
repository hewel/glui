use std::ops::Range;

use anyrender::{Glyph, GlyphPixelSnap, PaintScene};
use kurbo::{Affine, Line, Point, Rect, Stroke, Vec2};
use parley::{
    Affinity, Alignment, AlignmentOptions, Cursor, FontContext, FontWeight, Layout, LayoutContext,
    LineHeight, OverflowWrap, PositionedLayoutItem, Selection, StyleProperty,
};
use peniko::{Color, Fill};
use taffy::prelude::{AvailableSpace, Size};
use unicode_segmentation::UnicodeSegmentation;

use super::AA;
use crate::app::style::{TextAlign, TextStyle, TextWrap};

#[derive(Default)]
pub(super) struct Shaper {
    fonts: FontContext,
    context: LayoutContext<()>,
    scratch: String,
    boundaries: Vec<usize>,
}

impl Shaper {
    pub fn shape(
        &mut self,
        layout: &mut Layout<()>,
        value: &str,
        style: TextStyle,
        scale: f32,
        underline: Option<Range<usize>>,
    ) {
        let mut builder = self
            .context
            .ranged_builder(&mut self.fonts, value, scale, true);
        builder.push_default(StyleProperty::FontSize(style.size));
        builder.push_default(StyleProperty::FontWeight(FontWeight::new(style.weight)));
        if style.tracking != 0.0 {
            builder.push_default(StyleProperty::LetterSpacing(style.tracking * style.size));
        }
        if let Some(height) = style.line_height {
            builder.push_default(StyleProperty::LineHeight(LineHeight::FontSizeRelative(
                height,
            )));
        }
        if matches!(style.wrap, TextWrap::Wrap) {
            builder.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere));
        }
        if let Some(range) = underline {
            builder.push(StyleProperty::Underline(true), range);
        }
        builder.build_into(layout, value);
        layout.set_alignment(
            match style.align {
                TextAlign::Left => Alignment::Left,
                TextAlign::Center => Alignment::Center,
                TextAlign::Right => Alignment::Right,
            },
            AlignmentOptions::default(),
        );
    }

    fn ellipsize(
        &mut self,
        label: &mut Layout<()>,
        value: &str,
        style: TextStyle,
        scale: f32,
        width: f32,
    ) {
        let value = value.split(['\n', '\r']).next().unwrap_or_default();
        let mut boundaries = std::mem::take(&mut self.boundaries);
        let mut scratch = std::mem::take(&mut self.scratch);
        boundaries.clear();
        boundaries.extend(value.grapheme_indices(true).map(|(idx, _)| idx));
        boundaries.push(value.len());
        let mut lo = 0;
        let mut hi = boundaries.len();
        while lo < hi {
            let at = (lo + hi) / 2;
            scratch.clear();
            scratch.push_str(&value[..boundaries[at]]);
            scratch.push('…');
            self.shape(label, &scratch, style, scale, None);
            label.break_all_lines(None);
            if label.full_width() <= width {
                lo = at + 1;
            } else {
                hi = at;
            }
        }
        scratch.clear();
        scratch.push_str(&value[..boundaries[lo.saturating_sub(1)]]);
        scratch.push('…');
        self.shape(label, &scratch, style, scale, None);
        label.break_all_lines(None);
        self.boundaries = boundaries;
        self.scratch = scratch;
    }
}

#[derive(Default)]
pub(super) struct TextBlock {
    pub layout: Layout<()>,
    ellipsis: Option<Layout<()>>,
    use_ellipsis: bool,
    bounds_at: Option<f32>,
    line_width: Option<f32>,
    broken: bool,
    min: f32,
    max: f32,
    pub offset: Vec2,
    pub caret: Option<Rect>,
    boundary_map: Vec<usize>,
    original_len: usize,
    pub placeholder: bool,
}

impl TextBlock {
    pub fn rebuild(
        &mut self,
        shaper: &mut Shaper,
        value: &str,
        style: TextStyle,
        scale: f32,
        password: bool,
        placeholder: bool,
    ) {
        self.original_len = if placeholder { 0 } else { value.len() };
        self.placeholder = placeholder;
        self.boundary_map.clear();
        if password && !placeholder {
            let mut display = std::mem::take(&mut shaper.scratch);
            display.clear();
            self.boundary_map
                .extend(value.grapheme_indices(true).map(|(idx, _)| idx));
            for _ in &self.boundary_map {
                display.push('•');
            }
            self.boundary_map.push(value.len());
            shaper.shape(&mut self.layout, &display, style, scale, None);
            shaper.scratch = display;
        } else {
            shaper.shape(&mut self.layout, value, style, scale, None);
        }
        let widths = self.layout.calculate_content_widths();
        self.min = widths.min;
        self.max = widths.max;
        self.broken = false;
        self.bounds_at = None;
        self.use_ellipsis = false;
        self.caret = None;
    }

    pub fn to_shaped(&self, original: usize) -> usize {
        if self.boundary_map.is_empty() {
            original.min(self.original_len)
        } else {
            self.boundary_map
                .partition_point(|&offset| offset <= original)
                .saturating_sub(1)
                * '•'.len_utf8()
        }
    }

    fn from_shaped(&self, index: usize) -> usize {
        if self.boundary_map.is_empty() {
            index.min(self.original_len)
        } else {
            self.boundary_map[(index / '•'.len_utf8()).min(self.boundary_map.len() - 1)]
        }
    }

    pub fn at_point(&self, point: Point) -> usize {
        let point = point - self.offset;
        let cursor = Cursor::from_point(&self.layout, point.x as f32, point.y as f32);
        self.from_shaped(cursor.index())
    }

    pub fn move_lines(&self, byte: usize, lines: i32) -> usize {
        let selection =
            Selection::from_byte_index(&self.layout, self.to_shaped(byte), Affinity::Upstream);
        let focus = selection
            .move_lines(&self.layout, lines as isize, false)
            .focus();
        self.from_shaped(focus.index())
    }

    pub fn move_horizontal(
        &self,
        anchor: usize,
        caret: usize,
        direction: i32,
        word: bool,
        extend: bool,
    ) -> Option<usize> {
        let cursor =
            |byte| Cursor::from_byte_index(&self.layout, self.to_shaped(byte), Affinity::Upstream);
        let selection = Selection::new(cursor(anchor), cursor(caret));
        let layout = &self.layout;
        let result = match (direction, word) {
            (-1, true) => selection.previous_visual_word(layout, extend),
            (1, true) => selection.next_visual_word(layout, extend),
            (-1, false) => selection.previous_visual(layout, extend),
            (1, false) => selection.next_visual(layout, extend),
            (-2, _) => selection.line_start(layout, extend),
            (2, _) => selection.line_end(layout, extend),
            _ => return None,
        };
        Some(self.from_shaped(result.focus().index()))
    }

    fn reflow(&mut self, width: Option<f32>) {
        if !self.broken || self.line_width != width {
            self.layout.break_all_lines(width);
            self.line_width = width;
            self.broken = true;
        }
    }

    pub fn measure(
        &mut self,
        width: Option<f32>,
        available: AvailableSpace,
        wrap: bool,
        scale: f32,
        reserve_caret: bool,
    ) -> Size<f32> {
        let room = width.or(match available {
            AvailableSpace::Definite(w) => Some(w),
            _ => None,
        });
        let limit = if wrap {
            match (room, available) {
                (Some(w), _) => Some(w.max(0.0)),
                (_, AvailableSpace::MinContent) => Some(self.min),
                _ => None,
            }
        } else {
            None
        };
        // Taffy snaps both edges to physical pixels. Don't hand back a
        // fractional intrinsic width that can wrap to another line on paint.
        self.reflow(limit.map(f32::floor));
        let natural = self.layout.full_width().ceil();
        Size {
            width: room.filter(|_| wrap).map_or(natural, |w| natural.min(w))
                + if reserve_caret { scale } else { 0.0 },
            height: self.layout.height().ceil(),
        }
    }

    pub fn fit(
        &mut self,
        shaper: &mut Shaper,
        value: &str,
        style: TextStyle,
        scale: f32,
        width: f32,
        wrap: bool,
    ) {
        let can_truncate = style.wrap == TextWrap::Truncate;
        let changed = self.bounds_at != Some(width);
        self.reflow(wrap.then_some(width));
        if can_truncate && changed {
            self.use_ellipsis = self.max > width || self.layout.len() > 1;
            if self.use_ellipsis {
                shaper.ellipsize(
                    self.ellipsis.get_or_insert_with(Layout::default),
                    value,
                    style,
                    scale,
                    width,
                );
            }
        }
        self.bounds_at = Some(width);
    }

    pub fn visible(&self) -> &Layout<()> {
        if self.use_ellipsis {
            self.ellipsis.as_ref().unwrap()
        } else {
            &self.layout
        }
    }
}

pub(super) fn frame(
    layout: &Layout<()>,
    content: Rect,
    style: TextStyle,
    wrap: bool,
    multiline: bool,
    caret: Option<Rect>,
) -> Vec2 {
    let text_width = f64::from(layout.full_width());
    let text_height = f64::from(layout.height());
    let extra = (content.width() - text_width).max(0.0);
    let mut x = content.x0
        + if wrap {
            0.0
        } else {
            match style.align {
                TextAlign::Left => 0.0,
                TextAlign::Center => extra / 2.0,
                TextAlign::Right => extra,
            }
        };
    let mut y = if multiline {
        content.y0
    } else {
        content.y0 + (content.height() - text_height) / 2.0
    };
    if let Some(caret) = caret {
        if x + caret.x0 < content.x0 {
            x = content.x0 - caret.x0;
        }
        if x + caret.x1 > content.x1 {
            x = content.x1 - caret.x1;
        }
        if y + caret.y0 < content.y0 {
            y = content.y0 - caret.y0;
        }
        if y + caret.y1 > content.y1 {
            y = content.y1 - caret.y1;
        }
    }
    Vec2::new(x, y)
}

pub(super) fn caret_rect(
    layout: &Layout<()>,
    index: usize,
    scale: f64,
    size: f32,
    placeholder: bool,
) -> Rect {
    let width = scale.max(1.0);
    if !placeholder {
        let caret = Cursor::from_byte_index(layout, index, Affinity::Upstream)
            .geometry(layout, width as f32);
        if caret.y1 > caret.y0 {
            return Rect::new(caret.x0, caret.y0, caret.x1, caret.y1);
        }
    }
    let height = f64::from(size) * scale;
    let top = (f64::from(layout.height()) - height).max(0.0) / 2.0;
    Rect::new(0.0, top, width, top + height)
}

pub(super) fn draw_selection(
    target: &mut impl PaintScene,
    label: &Layout<()>,
    transform: Affine,
    (anchor, caret): (usize, usize),
    color: Color,
) {
    let anchor = Cursor::from_byte_index(label, anchor, Affinity::Downstream);
    let caret = Cursor::from_byte_index(label, caret, Affinity::Upstream);
    Selection::new(anchor, caret).geometry_with(label, |r, _| {
        target.fill(
            Fill::NonZero,
            transform,
            color,
            None,
            &Rect::new(r.x0, r.y0, r.x1, r.y1),
            AA,
        );
    });
}

pub(super) fn draw_label(
    target: &mut impl PaintScene,
    label: &Layout<()>,
    origin: Affine,
    ink: Color,
) {
    for line in label.lines() {
        for entry in line.items() {
            if let PositionedLayoutItem::GlyphRun(glyphs) = entry {
                let run = glyphs.run();
                target.draw_glyphs(
                    run.font(),
                    run.font_size(),
                    GlyphPixelSnap::Hinted,
                    bytemuck::cast_slice(run.normalized_coords()),
                    Vec2::ZERO,
                    Fill::NonZero,
                    ink,
                    1.0,
                    origin,
                    None,
                    glyphs.positioned_glyphs().map(|glyph| Glyph {
                        id: glyph.id.into(),
                        x: glyph.x,
                        y: glyph.y,
                    }),
                    AA,
                );
                if glyphs.style().underline.is_some() {
                    let x0 = f64::from(glyphs.offset());
                    let y = f64::from(glyphs.baseline() + run.font_size() * 0.1);
                    let underline = Line::new((x0, y), (x0 + f64::from(glyphs.advance()), y));
                    target.stroke(
                        &Stroke::new(f64::from(run.font_size() * 0.06).max(1.0)),
                        origin,
                        ink,
                        None,
                        &underline,
                        AA,
                    );
                }
            }
        }
    }
}
