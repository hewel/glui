import glui/motion as m

pub type Origin {
  OriginPercent(x: Int, y: Int)
  OriginPx(x: Int, y: Int)
  AnchorOrigin
}

pub type RevealAxis {
  Vertical
  Horizontal
}

pub type Style {
  Padding(Int)
  Gap(Int)
  Width(Int)
  Height(Int)
  Radius(Int)
  TextSize(Int)
  TextColor(Int)
  Background(Int)
  Hover(List(Style))
  Start
  Property(String, Int, Int, Int, Int)
  Token(String, Int)
  ColorToken(String, String)
  Rule(String, Int, List(Style))
  Tint(String, String, Int, Int, Int)
  TokenRgba(String, Int)
  Outset(Int, Int, Int, Int, Int)
  Contact(Int, Int, Int, Int, Int)
  InsetShadow(Int, Int, Int, Int, Int)
  Transitions(List(m.Property), m.Timing)
  TransitionDelay(List(m.Property), Int)
  TransformOrigin(Origin)
  EnterFrom(List(m.Value), m.Timing)
  ExitTo(List(m.Value), m.Timing)
  Animate(m.Clip, m.Playback)
  Flip(m.Timing)
  Reveal(Bool, RevealAxis, m.Timing)
  Collapse(Bool, m.Timing)
}

pub fn transform_origin(origin: Origin) -> Style {
  TransformOrigin(origin)
}

pub fn enter_from(values: List(m.Value), over timing: m.Timing) -> Style {
  EnterFrom(values, timing)
}

/// Declare exit targets. Removing a node does not delay its unmount.
pub fn exit_to(values: List(m.Value), over timing: m.Timing) -> Style {
  ExitTo(values, timing)
}

/// Change the run number to replay a finite clip. Decorative loops require
/// positive total duration and respect the system reduced-motion preference.
pub fn animate(clip: m.Clip, playback mode: m.Playback) -> Style {
  Animate(clip, mode)
}

/// Animate surviving direct children of a keyed list when their layout
/// position changes within the list container.
pub fn flip(over timing: m.Timing) -> Style {
  Flip(timing)
}

/// Clip-reveal or hide content along an axis without reflowing siblings.
pub fn reveal(
  open open: Bool,
  axis axis: RevealAxis,
  over timing: m.Timing,
) -> Style {
  Reveal(open, axis, timing)
}

/// Animate a vertical container's layout height between zero and its
/// natural height, moving siblings and restoring auto height at rest.
pub fn collapse(open open: Bool, over timing: m.Timing) -> Style {
  Collapse(open, timing)
}

fn value(property: String, n: Int) -> Style {
  Property(property, n, 0, 0, 0)
}

pub fn p(units: Int) -> Style {
  Padding(units * 4)
}

pub fn px(units: Int) -> Style {
  value("padding_x", units * 4)
}

pub fn py(units: Int) -> Style {
  value("padding_y", units * 4)
}

pub fn padding(top: Int, right: Int, bottom: Int, left: Int) -> Style {
  Property("padding_sides", top, right, bottom, left)
}

pub fn margin(units: Int) -> Style {
  value("margin", units * 4)
}

pub fn margin_x(units: Int) -> Style {
  value("margin_x", units * 4)
}

pub fn margin_y(units: Int) -> Style {
  value("margin_y", units * 4)
}

pub fn margin_sides(top: Int, right: Int, bottom: Int, left: Int) -> Style {
  Property("margin_sides", top, right, bottom, left)
}

pub fn gap_x(units: Int) -> Style {
  value("gap_x", units * 4)
}

pub fn gap_y(units: Int) -> Style {
  value("gap_y", units * 4)
}

pub fn gap(units: Int) -> Style {
  Gap(units * 4)
}

pub fn w(units: Int) -> Style {
  Width(units * 4)
}

pub fn h(units: Int) -> Style {
  Height(units * 4)
}

pub fn w_px(px: Int) -> Style {
  Width(px)
}

pub fn h_px(px: Int) -> Style {
  Height(px)
}

pub fn w_percent(percent: Int) -> Style {
  Property("width", percent, 1, 0, 0)
}

pub fn h_percent(percent: Int) -> Style {
  Property("height", percent, 1, 0, 0)
}

pub fn min_w(units: Int) -> Style {
  value("min_width", units * 4)
}

pub fn min_h(units: Int) -> Style {
  value("min_height", units * 4)
}

pub fn max_w(units: Int) -> Style {
  value("max_width", units * 4)
}

pub fn max_h(units: Int) -> Style {
  value("max_height", units * 4)
}

pub fn min_w_percent(percent: Int) -> Style {
  Property("min_width", percent, 1, 0, 0)
}

pub fn min_h_percent(percent: Int) -> Style {
  Property("min_height", percent, 1, 0, 0)
}

pub fn max_w_percent(percent: Int) -> Style {
  Property("max_width", percent, 1, 0, 0)
}

pub fn max_h_percent(percent: Int) -> Style {
  Property("max_height", percent, 1, 0, 0)
}

pub fn aspect(width: Int, height: Int) -> Style {
  Property("aspect", width, height, 0, 0)
}

pub fn rounded_px(px: Int) -> Style {
  Radius(px)
}

pub fn rounded_corners(tl: Int, tr: Int, br: Int, bl: Int) -> Style {
  Property("corners", tl, tr, br, bl)
}

pub fn rounded_top(px: Int) -> Style {
  rounded_corners(px, px, 0, 0)
}

pub fn rounded_bottom(px: Int) -> Style {
  rounded_corners(0, 0, px, px)
}

pub fn rounded_left(px: Int) -> Style {
  rounded_corners(px, 0, 0, px)
}

pub fn rounded_right(px: Int) -> Style {
  rounded_corners(0, px, px, 0)
}

/// Use circular corner arcs (the default).
pub fn corners_round() -> Style {
  value("corner_shape", 0)
}

/// Use continuous corners that ease smoothly into straight edges.
pub fn corners_continuous() -> Style {
  value("corner_shape", 1)
}

/// Pack four byte channels as 0xRRGGBBAA for RGBA paints, not RGB helpers.
pub fn rgba(r: Int, g: Int, b: Int, a: Int) -> Int {
  r * 16_777_216 + g * 65_536 + b * 256 + a
}

pub fn bg_rgba(r: Int, g: Int, b: Int, a: Int) -> Style {
  value("bg_rgba", rgba(r, g, b, a))
}

pub fn text_rgba(r: Int, g: Int, b: Int, a: Int) -> Style {
  value("text_rgba", rgba(r, g, b, a))
}

/// Percent multiplies the token's own alpha.
pub fn bg_token_alpha(name: String, percent: Int) -> Style {
  Tint("background", name, percent, -2, 0)
}

pub fn text_token_alpha(name: String, percent: Int) -> Style {
  Tint("text_color", name, percent, -2, 0)
}

pub fn border(px: Int, rgb: Int) -> Style {
  Property("border", px, rgb, 0, 0)
}

pub fn hairline(rgb: Int) -> Style {
  border(-1, rgb)
}

pub fn border_rgba(px: Int, r: Int, g: Int, b: Int, a: Int) -> Style {
  Property("border", px, rgba(r, g, b, a), 1, 0)
}

pub fn border_color(rgb: Int) -> Style {
  border(-2, rgb)
}

pub fn border_color_rgba(color: Int) -> Style {
  Property("border", -2, color, 1, 0)
}

pub fn border_token(name: String) -> Style {
  ColorToken("border", name)
}

pub fn border_token_alpha(name: String, percent: Int) -> Style {
  Tint("border", name, percent, -2, 0)
}

pub fn border_px_token(px: Int, name: String) -> Style {
  Tint("border", name, 100, px, 0)
}

pub fn hairline_token(name: String) -> Style {
  border_px_token(-1, name)
}

pub fn border_top(px: Int, rgb: Int) -> Style {
  Property("border_top", px, rgb, 0, 0)
}

pub fn border_right(px: Int, rgb: Int) -> Style {
  Property("border_right", px, rgb, 0, 0)
}

pub fn border_bottom(px: Int, rgb: Int) -> Style {
  Property("border_bottom", px, rgb, 0, 0)
}

pub fn border_left(px: Int, rgb: Int) -> Style {
  Property("border_left", px, rgb, 0, 0)
}

pub fn border_top_rgba(px: Int, color: Int) -> Style {
  Property("border_top", px, color, 1, 0)
}

pub fn border_right_rgba(px: Int, color: Int) -> Style {
  Property("border_right", px, color, 1, 0)
}

pub fn border_bottom_rgba(px: Int, color: Int) -> Style {
  Property("border_bottom", px, color, 1, 0)
}

pub fn border_left_rgba(px: Int, color: Int) -> Style {
  Property("border_left", px, color, 1, 0)
}

pub fn border_top_token(px: Int, name: String) -> Style {
  Tint("border_top", name, 100, px, 0)
}

pub fn border_right_token(px: Int, name: String) -> Style {
  Tint("border_right", name, 100, px, 0)
}

pub fn border_bottom_token(px: Int, name: String) -> Style {
  Tint("border_bottom", name, 100, px, 0)
}

pub fn border_left_token(px: Int, name: String) -> Style {
  Tint("border_left", name, 100, px, 0)
}

pub fn border_top_token_alpha(px: Int, name: String, percent: Int) -> Style {
  Tint("border_top", name, percent, px, 0)
}

pub fn border_right_token_alpha(px: Int, name: String, percent: Int) -> Style {
  Tint("border_right", name, percent, px, 0)
}

pub fn border_bottom_token_alpha(px: Int, name: String, percent: Int) -> Style {
  Tint("border_bottom", name, percent, px, 0)
}

pub fn border_left_token_alpha(px: Int, name: String, percent: Int) -> Style {
  Tint("border_left", name, percent, px, 0)
}

/// Paint-only inner borders render inside the box perimeter without affecting
/// layout dimensions or content insets.
pub fn inner_border(px: Int, rgb: Int) -> Style {
  Property("inner_border", px, rgb, 0, 0)
}

pub fn inner_hairline(rgb: Int) -> Style {
  inner_border(-1, rgb)
}

pub fn inner_border_rgba(px: Int, r: Int, g: Int, b: Int, a: Int) -> Style {
  Property("inner_border", px, rgba(r, g, b, a), 1, 0)
}

pub fn inner_border_color(rgb: Int) -> Style {
  inner_border(-2, rgb)
}

pub fn inner_border_color_rgba(color: Int) -> Style {
  Property("inner_border", -2, color, 1, 0)
}

pub fn inner_border_token(name: String) -> Style {
  ColorToken("inner_border", name)
}

pub fn inner_border_token_alpha(name: String, percent: Int) -> Style {
  Tint("inner_border", name, percent, -2, 0)
}

pub fn inner_border_px_token(px: Int, name: String) -> Style {
  Tint("inner_border", name, 100, px, 0)
}

pub fn inner_border_px_token_alpha(
  px: Int,
  name: String,
  percent: Int,
) -> Style {
  Tint("inner_border", name, percent, px, 0)
}

pub fn inner_hairline_token(name: String) -> Style {
  inner_border_px_token(-1, name)
}

pub fn inner_border_top(px: Int, rgb: Int) -> Style {
  Property("inner_border_top", px, rgb, 0, 0)
}

pub fn inner_border_right(px: Int, rgb: Int) -> Style {
  Property("inner_border_right", px, rgb, 0, 0)
}

pub fn inner_border_bottom(px: Int, rgb: Int) -> Style {
  Property("inner_border_bottom", px, rgb, 0, 0)
}

pub fn inner_border_left(px: Int, rgb: Int) -> Style {
  Property("inner_border_left", px, rgb, 0, 0)
}

pub fn inner_border_top_rgba(px: Int, color: Int) -> Style {
  Property("inner_border_top", px, color, 1, 0)
}

pub fn inner_border_right_rgba(px: Int, color: Int) -> Style {
  Property("inner_border_right", px, color, 1, 0)
}

pub fn inner_border_bottom_rgba(px: Int, color: Int) -> Style {
  Property("inner_border_bottom", px, color, 1, 0)
}

pub fn inner_border_left_rgba(px: Int, color: Int) -> Style {
  Property("inner_border_left", px, color, 1, 0)
}

pub fn inner_border_top_token(px: Int, name: String) -> Style {
  Tint("inner_border_top", name, 100, px, 0)
}

pub fn inner_border_right_token(px: Int, name: String) -> Style {
  Tint("inner_border_right", name, 100, px, 0)
}

pub fn inner_border_bottom_token(px: Int, name: String) -> Style {
  Tint("inner_border_bottom", name, 100, px, 0)
}

pub fn inner_border_left_token(px: Int, name: String) -> Style {
  Tint("inner_border_left", name, 100, px, 0)
}

pub fn inner_border_top_token_alpha(
  px: Int,
  name: String,
  percent: Int,
) -> Style {
  Tint("inner_border_top", name, percent, px, 0)
}

pub fn inner_border_right_token_alpha(
  px: Int,
  name: String,
  percent: Int,
) -> Style {
  Tint("inner_border_right", name, percent, px, 0)
}

pub fn inner_border_bottom_token_alpha(
  px: Int,
  name: String,
  percent: Int,
) -> Style {
  Tint("inner_border_bottom", name, percent, px, 0)
}

pub fn inner_border_left_token_alpha(
  px: Int,
  name: String,
  percent: Int,
) -> Style {
  Tint("inner_border_left", name, percent, px, 0)
}

/// The color is packed RGBA. Rings do not reserve layout space.
pub fn ring(width: Int, offset: Int, color: Int) -> Style {
  Property("ring", width, offset, color, 0)
}

pub fn ring_rgba(
  width: Int,
  offset: Int,
  r: Int,
  g: Int,
  b: Int,
  a: Int,
) -> Style {
  ring(width, offset, rgba(r, g, b, a))
}

pub fn ring_token(width: Int, offset: Int, name: String) -> Style {
  Tint("ring", name, 100, width, offset)
}

pub fn ring_token_alpha(
  width: Int,
  offset: Int,
  name: String,
  percent: Int,
) -> Style {
  Tint("ring", name, percent, width, offset)
}

pub fn ring_inset(width: Int, color: Int) -> Style {
  ring(width, -1, color)
}

pub fn ring_inset_token(width: Int, name: String) -> Style {
  ring_token(width, -1, name)
}

pub fn shadow(dx: Int, dy: Int, blur: Int, rgb: Int) -> Style {
  Property("shadow", dx, dy, blur, rgb)
}

/// Primary, contact and inset layers cascade independently. Colors are packed RGBA.
pub fn shadow_rgba(
  dx: Int,
  dy: Int,
  blur: Int,
  spread: Int,
  color: Int,
) -> Style {
  Outset(dx, dy, blur, spread, color)
}

pub fn shadow_contact(
  dx: Int,
  dy: Int,
  blur: Int,
  spread: Int,
  color: Int,
) -> Style {
  Contact(dx, dy, blur, spread, color)
}

pub fn shadow_inset(
  dx: Int,
  dy: Int,
  blur: Int,
  spread: Int,
  color: Int,
) -> Style {
  InsetShadow(dx, dy, blur, spread, color)
}

pub fn shadow_xs() -> Style {
  Outset(0, 1, 2, 0, 0x0B19140E)
}

pub fn shadow_sm() -> Style {
  Outset(0, 1, 3, 0, 0x0B191412)
}

pub fn shadow_md() -> Style {
  Outset(0, 4, 12, -2, 0x0B191418)
}

pub fn shadow_md_contact() -> Style {
  Contact(0, 1, 3, 0, 0x0B19140D)
}

pub fn shadow_lg() -> Style {
  Outset(0, 12, 28, -6, 0x0B191424)
}

pub fn shadow_lg_contact() -> Style {
  Contact(0, 4, 8, -2, 0x0B191412)
}

/// Packed RGBA stops. Zero degrees runs down, 45 down-right, 90 right.
pub fn gradient_rgba(from: Int, to: Int, degrees: Int) -> Style {
  Property("gradient_rgba", from, to, degrees, 0)
}

pub fn gradient_angle(from: Int, to: Int, degrees: Int) -> Style {
  gradient_rgba(from * 256 + 255, to * 256 + 255, degrees)
}

pub fn gradient(from: Int, to: Int) -> Style {
  Property("gradient", from, to, 0, 0)
}

pub fn transition(property: m.Property, over timing: m.Timing) -> Style {
  Transitions([property], timing)
}

pub fn transitions(
  properties: List(m.Property),
  over timing: m.Timing,
) -> Style {
  Transitions(properties, timing)
}

pub fn transition_delay(
  properties: List(m.Property),
  milliseconds ms: Int,
) -> Style {
  TransitionDelay(properties, ms)
}

/// Add to the horizontal translation, towards the left in RTL and right in LTR.
/// This cascades independently of `translate` and preserves its vertical offset.
pub fn translate_inline(px: Int) -> Style {
  Property("translate_inline", px, 0, 0, 0)
}

pub fn translate(x: Int, y: Int) -> Style {
  Property("translate", x, y, 0, 0)
}

/// Translate by percentages of the element's own width and height.
pub fn translate_percent(x: Int, y: Int) -> Style {
  Property("translate_percent", x, y, 0, 0)
}

/// Add a percentage of the element's width, left in RTL and right in LTR.
pub fn translate_inline_percent(percent: Int) -> Style {
  Property("translate_inline_percent", percent, 0, 0, 0)
}

pub fn rotate(degrees: Int) -> Style {
  value("rotate", degrees)
}

pub fn scale(percent: Int) -> Style {
  value("scale", percent)
}

pub fn opacity(percent: Int) -> Style {
  value("opacity", percent)
}

pub fn text_px(px: Int) -> Style {
  TextSize(px)
}

pub fn weight(value: Int) -> Style {
  Property("weight", value, 0, 0, 0)
}

pub fn tabular_nums() -> Style {
  value("tabular_nums", 1)
}

pub fn italic() -> Style {
  value("italic", 1)
}

pub fn bold() -> Style {
  weight(700)
}

pub fn tracking(thousandths_em: Int) -> Style {
  value("tracking", thousandths_em)
}

pub fn line_height(percent: Int) -> Style {
  value("line_height", percent)
}

pub fn align_left() -> Style {
  value("text_align", 1)
}

pub fn align_center() -> Style {
  value("text_align", 2)
}

pub fn align_right() -> Style {
  value("text_align", 3)
}

pub fn text_wrap() -> Style {
  value("text_wrap", 1)
}

pub fn nowrap() -> Style {
  value("text_wrap", 0)
}

pub fn truncate() -> Style {
  value("text_wrap", 2)
}

pub fn text_color(rgb: Int) -> Style {
  TextColor(rgb)
}

pub fn text_token(name: String) -> Style {
  ColorToken("text_color", name)
}

pub fn bg(rgb: Int) -> Style {
  Background(rgb)
}

pub fn bg_token(name: String) -> Style {
  ColorToken("background", name)
}

pub fn start() -> Style {
  Start
}

pub fn center() -> Style {
  value("main", 2)
}

pub fn end() -> Style {
  value("main", 3)
}

pub fn between() -> Style {
  value("main", 4)
}

pub fn around() -> Style {
  value("main", 5)
}

pub fn items_start() -> Style {
  value("cross", 1)
}

pub fn items_center() -> Style {
  value("cross", 2)
}

pub fn items_end() -> Style {
  value("cross", 3)
}

pub fn stretch() -> Style {
  value("cross", 4)
}

pub fn baseline() -> Style {
  value("cross", 5)
}

pub fn grow() -> Style {
  value("grow", 1)
}

pub fn shrink() -> Style {
  value("shrink", 1)
}

pub fn wrap() -> Style {
  value("wrap", 1)
}

pub fn wrap_reverse() -> Style {
  value("wrap", 2)
}

pub fn basis_px(px: Int) -> Style {
  value("basis", px)
}

pub fn basis_percent(percent: Int) -> Style {
  Property("basis", percent, 1, 0, 0)
}

pub fn flex_row() -> Style {
  value("direction", 1)
}

pub fn flex_column() -> Style {
  value("direction", 2)
}

pub fn row_reverse() -> Style {
  value("direction", 3)
}

pub fn column_reverse() -> Style {
  value("direction", 4)
}

pub fn flex() -> Style {
  value("layout", 0)
}

pub fn grid(columns: Int) -> Style {
  value("layout", columns)
}

pub fn grid_span(columns: Int) -> Style {
  value("span", columns)
}

pub fn stack() -> Style {
  value("layout", 65)
}

pub fn absolute() -> Style {
  value("position", 1)
}

pub fn relative() -> Style {
  value("position", 0)
}

pub fn inset(top: Int, right: Int, bottom: Int, left: Int) -> Style {
  Property("inset", top, right, bottom, left)
}

pub fn top(px: Int) -> Style {
  value("top", px)
}

pub fn right(px: Int) -> Style {
  value("right", px)
}

pub fn bottom(px: Int) -> Style {
  value("bottom", px)
}

pub fn left(px: Int) -> Style {
  value("left", px)
}

pub fn clip() -> Style {
  value("overflow", 1)
}

pub fn scroll() -> Style {
  value("overflow", 2)
}

pub fn overflow_visible() -> Style {
  value("overflow", 0)
}

pub fn hover(styles: List(Style)) -> Style {
  Hover(styles)
}

pub fn focus(styles: List(Style)) -> Style {
  Rule("focus", 0, styles)
}

pub fn focus_visible(styles: List(Style)) -> Style {
  Rule("focus_visible", 0, styles)
}

pub fn active(styles: List(Style)) -> Style {
  Rule("active", 0, styles)
}

pub fn disabled(styles: List(Style)) -> Style {
  Rule("disabled", 0, styles)
}

pub fn selected(styles: List(Style)) -> Style {
  Rule("selected", 0, styles)
}

pub fn checked(styles: List(Style)) -> Style {
  Rule("checked", 0, styles)
}

pub fn invalid(styles: List(Style)) -> Style {
  Rule("invalid", 0, styles)
}

pub fn at_min_width(px: Int, styles: List(Style)) -> Style {
  Rule("min_width", px, styles)
}

pub fn at_max_width(px: Int, styles: List(Style)) -> Style {
  Rule("max_width", px, styles)
}
