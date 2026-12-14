import gleam/int
import lusx
import lusx/style as s
import ui
import ui/canvas.{CubicTo, Point}

pub fn box(children: List(ui.Node(msg))) -> ui.Node(msg) {
  column(children)
}

pub fn row(children: List(ui.Node(msg))) -> ui.Node(msg) {
  ui.row(children) |> lusx.inline([s.gap(3), s.items_center(), s.start()])
}

pub fn column(children: List(ui.Node(msg))) -> ui.Node(msg) {
  ui.column(children) |> lusx.inline([s.gap(3), s.stretch(), s.start()])
}

pub fn grid(columns: Int, children: List(ui.Node(msg))) -> ui.Node(msg) {
  column(children)
  |> lusx.inline([s.grid(int.max(1, columns)), s.w_percent(100)])
}

pub fn stack(children: List(ui.Node(msg))) -> ui.Node(msg) {
  ui.column(children) |> lusx.inline([s.stack()])
}

pub fn spacer() -> ui.Node(msg) {
  ui.column([]) |> lusx.inline([s.grow()])
}

pub fn text(value: String) -> ui.Node(msg) {
  ui.text(value)
  |> lusx.inline([
    s.text_px(14),
    s.line_height(145),
    s.text_token("text"),
    s.align_left(),
  ])
}

pub fn muted(value: String) -> ui.Node(msg) {
  text(value) |> lusx.inline([s.text_px(13), s.text_token("muted")])
}

pub fn heading(value: String, level: Int) -> ui.Node(msg) {
  let size = case level {
    1 -> 24
    2 -> 18
    _ -> 15
  }
  text(value)
  |> ui.attr("role", "heading")
  |> ui.attr("a11y_level", int.to_string(int.clamp(level, 1, 6)))
  |> ui.label(value)
  |> lusx.inline([s.text_px(size), s.weight(600), s.line_height(130)])
}

pub fn label(value: String) -> ui.Node(msg) {
  text(value)
  |> ui.attr("role", "label")
  |> lusx.inline([s.text_px(13), s.weight(600)])
}

pub fn control(
  node: ui.Node(msg),
  id: String,
  role: String,
  title: String,
  disabled: Bool,
) -> ui.Node(msg) {
  node
  |> ui.attr("id", id)
  |> ui.attr("role", role)
  |> ui.label(title)
  |> ui.attr("tab_index", "0")
  |> ui.disabled(disabled)
}

pub fn focus_ring() -> s.Style {
  s.focus_visible([s.ring_token(2, 2, "focus_ring")])
}

pub fn progress(title: String, value: Int) -> ui.Node(msg) {
  let percent = int.clamp(value, 0, 100)
  row([
    ui.row([])
    |> lusx.inline([
      s.w_percent(percent),
      s.h(2),
      s.bg_token("accent"),
      s.rounded_px(4),
    ]),
  ])
  |> ui.attr("role", "progressbar")
  |> ui.attr("a11y_value", int.to_string(percent))
  |> ui.attr("a11y_min", "0")
  |> ui.attr("a11y_max", "100")
  |> ui.label(title)
  |> lusx.inline([
    s.w_percent(100),
    s.h(2),
    s.gap(0),
    s.rounded_px(4),
    s.bg_token("disabled"),
  ])
}

pub fn spinner(title: String, phase: Int) -> ui.Node(msg) {
  let arc =
    canvas.path(Point(20.0, 11.0), [
      CubicTo(Point(20.0, 15.97), Point(15.97, 20.0), Point(11.0, 20.0)),
      CubicTo(Point(6.03, 20.0), Point(2.0, 15.97), Point(2.0, 11.0)),
      CubicTo(Point(2.0, 6.03), Point(6.03, 2.0), Point(11.0, 2.0)),
    ])
  ui.row([])
  |> canvas.draw(canvas.Logical, [
    canvas.stroke(
      arc,
      canvas.StrokeStyle(2.5, canvas.RoundCap, canvas.RoundJoin),
      canvas.Solid(canvas.rgb(0x238d79)),
    ),
  ])
  |> ui.attr("role", "status")
  |> ui.label(title)
  |> lusx.inline([s.w_px(22), s.h_px(22), s.rotate(phase % 8 * 45)])
}

pub fn image(source: String, description: String) -> ui.Node(msg) {
  ui.column([])
  |> ui.attr("role", "img")
  |> ui.label(description)
  |> ui.attr("image", source)
  |> lusx.inline([
    s.w_percent(100),
    s.aspect(30, 13),
    s.rounded_px(8),
    s.border_px_token(1, "border_subtle"),
  ])
}

pub fn icon(name: String, description: String) -> ui.Node(msg) {
  ui.column([])
  |> ui.attr("role", case description {
    "" -> "presentation"
    _ -> "img"
  })
  |> ui.label(description)
  |> ui.attr("image", "icon:" <> name)
  |> lusx.inline([s.w(5), s.h(5)])
}

pub fn avatar(initials: String, name: String) -> ui.Node(msg) {
  row([
    text(initials)
    |> lusx.inline([s.bold(), s.text_token("accent"), s.align_center()]),
  ])
  |> ui.attr("role", "img")
  |> ui.label(name)
  |> lusx.inline([
    s.w(11),
    s.h(11),
    s.rounded_px(22),
    s.bg_token("selected_surface"),
    s.center(),
  ])
}

pub fn divider() -> ui.Node(msg) {
  ui.row([])
  |> ui.attr("role", "separator")
  |> lusx.inline([s.w_percent(100), s.h_px(1), s.bg_token("border_subtle")])
}

/// A bordered section for fixed workspace columns on the same plane.
pub fn section(children: List(ui.Node(msg))) -> ui.Node(msg) {
  column(children)
  |> lusx.inline([
    s.p(5),
    s.rounded_px(12),
    s.bg_token("panel"),
    s.border_px_token(1, "border_subtle"),
  ])
}

pub fn card(children: List(ui.Node(msg))) -> ui.Node(msg) {
  section(children) |> lusx.inline([s.shadow_sm()])
}

pub fn panel(children: List(ui.Node(msg))) -> ui.Node(msg) {
  column(children)
  |> lusx.inline([
    s.p(4),
    s.rounded_px(10),
    s.bg_token("subtle"),
    s.border_px_token(1, "border_subtle"),
  ])
}

pub fn scroll_area(
  title: String,
  height: Int,
  children: List(ui.Node(msg)),
) -> ui.Node(msg) {
  column(children)
  |> ui.attr("role", "region")
  |> ui.label(title)
  |> ui.attr("tab_index", "0")
  |> lusx.inline([
    s.h_px(height),
    s.w_percent(100),
    s.scroll(),
    s.focus_visible([s.ring_inset_token(2, "focus_ring")]),
  ])
}

pub fn selection_style() -> s.Style {
  s.selected([
    s.bg_token("selected_surface"),
    s.text_token("selected_ink"),
    s.weight(600),
  ])
}
