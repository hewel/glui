use taffy::{
    geometry::Point as FlexPoint,
    prelude::{
        AlignItems, Display, FlexDirection, FlexWrap, FromLength, FromPercent, JustifyContent,
        Line, Position, Rect as FlexRect, Size, Style as FlexStyle, TaffyAuto, auto,
        evenly_sized_tracks, length, line, percent, span,
    },
    style::{Direction, Overflow as FlexOverflow},
};

use super::{Kind, Node, Overflow, Resolved, TextWrap};
use crate::app::{
    access,
    paint::{Shaper, contrast, contrast_ink},
    style::{Dimension, TextAlign},
};

pub(super) fn tune_style(
    style: &mut Resolved,
    node: &Node,
    root: bool,
    shaper: &mut Shaper,
    system_high_contrast: bool,
    system_locale: &str,
) {
    use parley::{BaseDirection, Language};

    let inherited_rtl = style.rtl;
    if root || !node.attrs.locale.is_empty() {
        let locale = if node.attrs.locale.is_empty() {
            system_locale
        } else {
            &node.attrs.locale
        };
        style.text.locale = Language::parse(locale).ok();
        style.rtl = access::is_rtl(locale);
        if style.rtl {
            style.text.base_direction = BaseDirection::Rtl;
        } else {
            style.text.base_direction = BaseDirection::Auto;
        }
    }
    match node.attrs.direction.as_str() {
        "ltr" => {
            style.rtl = false;
            style.text.base_direction = BaseDirection::Ltr;
        }
        "rtl" => {
            style.rtl = true;
            style.text.base_direction = BaseDirection::Rtl;
        }
        "auto" => {
            style.rtl = style
                .text
                .locale
                .is_some_and(|locale| access::is_rtl(locale.as_str()));
            style.text.base_direction = BaseDirection::Auto;
        }
        _ => {}
    }
    // Resolution already added the inherited inline offset. A local direction
    // override reverses only that contribution, not the physical translation.
    if style.rtl != inherited_rtl {
        use crate::app::style::ResolvedKeyValue::{Inline, InlinePercent};
        let delta = if style.rtl { -2.0 } else { 2.0 };
        style.translate.0 += delta * style.translate_inline;
        style.translate_percent.0 += delta * style.translate_inline_percent;
        if let Some(motion) = &mut style.motion {
            let i = glui_bytecode::MotionProperty::Translate.index();
            for stop in [&mut motion.enter_from[i], &mut motion.exit_to[i]] {
                if let Some((Inline(x) | InlinePercent(x), _)) = stop {
                    *x = -*x;
                }
            }
        }
    }
    if style.rtl {
        style.text.align = match style.text.align {
            TextAlign::Left => TextAlign::Right,
            TextAlign::Right => TextAlign::Left,
            align @ (TextAlign::Start | TextAlign::Center) => align,
        };
    }
    if !node.attrs.font.is_empty() {
        style.text.font = shaper.font(&node.attrs.font).or(style.text.font);
    }
    style.high_contrast = match node.attrs.contrast.as_str() {
        "high" => true,
        "normal" => false,
        _ if root => system_high_contrast,
        _ => style.high_contrast,
    };
    if style.high_contrast {
        let surface = style.surface();
        let ink = style.ink.unwrap_or_else(|| contrast_ink(surface));
        if contrast(ink, surface) < 7.0 {
            style.ink = Some(contrast_ink(surface));
            style.local_ink = true;
        }
        // Preserve the surface hue, but use a solid backing for readable
        // text when the gradient would move through a range of contrasts.
        if let Some(last) = style.gradient_end_surface
            && contrast(style.ink.unwrap_or(ink), last) < 7.0
        {
            style.gradient = None;
            style.bg = Some(surface);
        }
    }
}

fn dimension<T: TaffyAuto + FromLength + FromPercent>(value: Dimension, zoom: f32) -> T {
    match value {
        Dimension::Auto => auto(),
        Dimension::Px(px) => length(px * zoom),
        Dimension::Percent(pct) => percent(pct),
    }
}

// Compare only the inputs consumed by flex_style. In particular, don't
// rebuild/allocate grid tracks in response to colors or other paint changes.
pub(super) fn flex_like(a: &Resolved, b: &Resolved) -> bool {
    a.rtl == b.rtl
        && a.width == b.width
        && a.height == b.height
        && a.min_width == b.min_width
        && a.min_height == b.min_height
        && a.max_width == b.max_width
        && a.max_height == b.max_height
        && a.aspect == b.aspect
        && a.padding == b.padding
        && a.margin == b.margin
        && a.gap_x == b.gap_x
        && a.gap_y == b.gap_y
        && a.main == b.main
        && a.cross == b.cross
        && a.grow == b.grow
        && a.shrink == b.shrink
        && a.wrap == b.wrap
        && a.direction == b.direction
        && a.basis == b.basis
        && a.grid == b.grid
        && a.stack == b.stack
        && a.span == b.span
        && a.absolute == b.absolute
        && a.inset == b.inset
        && a.overflow == b.overflow
        && a.border == b.border
        && (a.text.wrap == TextWrap::Truncate) == (b.text.wrap == TextWrap::Truncate)
}

pub(super) fn pin_height(flex: &mut FlexStyle, style: &Resolved, h: f32, zoom: f32) {
    let height = h * zoom;
    flex.size.height = length(height);
    flex.min_size.height = length(0.);
    flex.max_size.height = length(height);
    flex.overflow.y = FlexOverflow::Hidden;
    // Taffy floors the border box at the sum of its padding and borders.
    let [top, _, bottom, _] = style.border_px(zoom);
    let mut remaining = height;
    let mut inset = |px: f32| {
        let used = px.min(remaining);
        remaining -= used;
        used
    };
    flex.border.top = length(inset(top));
    flex.border.bottom = length(inset(bottom));
    flex.padding.top = length(inset(style.padding.top * zoom));
    flex.padding.bottom = length(inset(style.padding.bottom * zoom));
}

pub(super) fn flex_style(
    node: &Node,
    style: &Resolved,
    zoom: f32,
    viewport: Option<Size<f32>>,
    stacking: bool,
) -> FlexStyle {
    let grid = style.grid != 0;
    let [top, right, bottom, left] = style.border_px(zoom).map(length);
    let p = style.padding;
    let m = style.margin;
    let root_scroll = viewport.is_some() && style.overflow != Overflow::Clip;
    let overflow = if root_scroll || style.overflow == Overflow::Scroll {
        FlexOverflow::Scroll
    } else if style.overflow == Overflow::Clip
        || (node.kind == Kind::Input && node.attrs.mode != "multiline")
        || style.text.wrap == TextWrap::Truncate
    {
        FlexOverflow::Hidden
    } else {
        FlexOverflow::Visible
    };
    let cross = match style.cross {
        1 => AlignItems::START,
        2 => AlignItems::SAFE_CENTER,
        3 => AlignItems::END,
        4 => AlignItems::STRETCH,
        5 => AlignItems::BASELINE,
        _ if grid => AlignItems::STRETCH,
        _ => AlignItems::SAFE_CENTER,
    };
    let main = match style.main {
        1 => JustifyContent::START,
        2 => JustifyContent::SAFE_CENTER,
        3 => JustifyContent::END,
        4 => JustifyContent::SPACE_BETWEEN,
        5 => JustifyContent::SPACE_AROUND,
        _ if grid => JustifyContent::STRETCH,
        _ => JustifyContent::SAFE_CENTER,
    };
    let mut flex = FlexStyle {
        display: if grid { Display::Grid } else { Display::Flex },
        direction: if style.rtl {
            Direction::Rtl
        } else {
            Direction::Ltr
        },
        flex_direction: match style.direction {
            1 => FlexDirection::Row,
            2 => FlexDirection::Column,
            3 => FlexDirection::RowReverse,
            4 => FlexDirection::ColumnReverse,
            _ if node.kind == Kind::Row => FlexDirection::Row,
            _ => FlexDirection::Column,
        },
        flex_wrap: match style.wrap {
            1 => FlexWrap::Wrap,
            2 => FlexWrap::WrapReverse,
            _ => FlexWrap::NoWrap,
        },
        flex_basis: dimension(style.basis, zoom),
        flex_grow: style.grow,
        flex_shrink: style.shrink,
        align_items: cross,
        justify_items: cross,
        justify_content: main,
        position: if style.absolute {
            Position::Absolute
        } else {
            Position::Relative
        },
        overflow: FlexPoint {
            x: overflow,
            y: overflow,
        },
        size: viewport.map_or(
            Size {
                width: dimension(style.width, zoom),
                height: dimension(style.height, zoom),
            },
            |v| v.map(length),
        ),
        min_size: if viewport.is_some() {
            Size::auto()
        } else {
            Size {
                width: if style.text.wrap == TextWrap::Truncate
                    && style.min_width == Dimension::Auto
                {
                    length(0.0)
                } else {
                    dimension(style.min_width, zoom)
                },
                height: dimension(style.min_height, zoom),
            }
        },
        max_size: if viewport.is_some() {
            Size::auto()
        } else {
            Size {
                width: dimension(style.max_width, zoom),
                height: dimension(style.max_height, zoom),
            }
        },
        aspect_ratio: style.aspect,
        margin: FlexRect {
            top: length(m.top * zoom),
            right: length(m.right * zoom),
            bottom: length(m.bottom * zoom),
            left: length(m.left * zoom),
        },
        gap: Size {
            width: length(style.gap_x * zoom),
            height: length(style.gap_y * zoom),
        },
        padding: FlexRect {
            top: length(p.top * zoom),
            right: length(p.right * zoom),
            bottom: length(p.bottom * zoom),
            left: length(p.left * zoom),
        },
        border: FlexRect {
            top,
            right,
            bottom,
            left,
        },
        ..FlexStyle::default()
    };
    let [top, right, bottom, left] = style
        .inset
        .map(|value| value.map_or_else(auto, |px| length(px * zoom)));
    flex.inset = FlexRect {
        top,
        right,
        bottom,
        left,
    };
    if grid {
        flex.grid_template_columns = evenly_sized_tracks(style.grid);
        if style.stack {
            // The layers occupy the same cell. An auto row would grow to
            // fit a scroll pane's entire content instead of its viewport.
            flex.grid_template_rows = evenly_sized_tracks(1);
        }
    }
    if stacking && !style.absolute {
        let cell = || Line {
            start: line(1),
            end: line(2),
        };
        flex.grid_column = cell();
        flex.grid_row = cell();
    } else if style.span > 0 {
        flex.grid_column.end = span(style.span);
    }
    flex
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::paint::layout::content_rect_parts;
    use glui_bytecode::StyleRule;
    use kurbo::Rect;

    #[test]
    fn transition_metadata_and_inline_offsets_do_not_change_flex_layout() {
        use glui_bytecode::{MotionProperty, StyleValue, TimingSpec};
        let mut raw = glui_bytecode::Style::default();
        let base = StyleRule::default();
        raw.property(base, "translate_inline", [14, 0, 0, 0])
            .unwrap();
        raw.push(
            base,
            StyleValue::Transition(MotionProperty::Translate, TimingSpec::Spring(90)),
        );
        raw.push(
            base,
            StyleValue::TransitionDelay(MotionProperty::Translate, 30),
        );
        let resolved = crate::app::style::Style::from(raw).resolve(None, 0, 400., false);
        assert!(flex_like(&Resolved::default(), &resolved));
    }

    #[test]
    fn corner_shape_changes_paint_but_not_flex_layout() {
        let mut round = Resolved::default();
        round.radius = [20.; 4];
        let mut continuous = round.clone();
        continuous.corner_shape = crate::app::paint::CornerShape::Continuous;
        assert_ne!(round, continuous);
        assert!(flex_like(&round, &continuous));
    }

    #[test]
    fn side_widths_affect_layout_but_focus_paint_does_not() {
        let mut raw = glui_bytecode::Style::default();
        let base = StyleRule::default();
        raw.property(base, "border_left", [3, 0, 0, 0]).unwrap();
        raw.property(base, "border_bottom", [-1, 0, 0, 0]).unwrap();
        let focus = base.and("focus_visible", 0).unwrap();
        raw.color_token(focus, "border", "danger").unwrap();
        raw.tint(focus, "ring", "focus_ring", 75, 2, 1).unwrap();
        let style = crate::app::style::Style::from(raw);
        let plain = style.resolve(None, 0, 400.0, false);
        let focused = style.resolve(None, StyleRule::FOCUS_VISIBLE, 400.0, false);
        assert!(flex_like(&plain, &focused));
        assert!(!flex_like(&plain, &Resolved::default()));
        assert!(focused.ring.is_some() && focused.focus_rule);
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let content = content_rect_parts(Rect::new(0., 0., 40., 30.), &focused, scale);
            assert_eq!(
                content,
                Rect::new((3. * scale).floor().max(1.), 0., 40., 29.)
            );
        }
    }

    #[test]
    fn inner_border_does_not_affect_flex_layout_or_content_rect() {
        let mut raw = glui_bytecode::Style::default();
        let base = StyleRule::default();
        let hover = base.and("hover", 0).unwrap();
        raw.tint(hover, "inner_border", "danger", 100, 1, 0)
            .unwrap();
        raw.property(hover, "inner_border_left", [3, 0x2563EB, 0, 0])
            .unwrap();
        let style = crate::app::style::Style::from(raw);
        let resting = style.resolve(None, 0, 400.0, false);
        let hovered = style.resolve(None, StyleRule::HOVER, 400.0, false);
        assert!(!resting.has_inner_border());
        assert_eq!(resting.inner_border_widths(), [0.0; 4]);
        assert_eq!(hovered.inner_border_widths(), [1.0, 1.0, 1.0, 3.0]);
        assert!(flex_like(&resting, &hovered));
        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            assert_eq!(
                content_rect_parts(Rect::new(0., 0., 40., 30.), &resting, scale),
                content_rect_parts(Rect::new(0., 0., 40., 30.), &hovered, scale),
            );
        }
    }
}
