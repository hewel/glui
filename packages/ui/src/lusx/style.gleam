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

pub fn border(px: Int, rgb: Int) -> Style {
  Property("border", px, rgb, 0, 0)
}

pub fn shadow(dx: Int, dy: Int, blur: Int, rgb: Int) -> Style {
  Property("shadow", dx, dy, blur, rgb)
}

pub fn gradient(from: Int, to: Int) -> Style {
  Property("gradient", from, to, 0, 0)
}

pub fn translate(x: Int, y: Int) -> Style {
  Property("translate", x, y, 0, 0)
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
