import gleam/int
import glui/style as s
import glui
import glui/canvas.{CubicTo, Point}

pub fn box(children: List(glui.Node(msg))) -> glui.Node(msg) {
  column(children)
}

pub fn row(children: List(glui.Node(msg))) -> glui.Node(msg) {
  glui.row(children) |> glui.style([s.gap(3), s.items_center(), s.start()])
}

pub fn column(children: List(glui.Node(msg))) -> glui.Node(msg) {
  glui.column(children) |> glui.style([s.gap(3), s.stretch(), s.start()])
}

pub fn grid(columns: Int, children: List(glui.Node(msg))) -> glui.Node(msg) {
  column(children)
  |> glui.style([s.grid(int.max(1, columns)), s.w_percent(100)])
}

pub fn stack(children: List(glui.Node(msg))) -> glui.Node(msg) {
  glui.column(children) |> glui.style([s.stack()])
}

pub fn spacer() -> glui.Node(msg) {
  glui.column([]) |> glui.style([s.grow()])
}

pub fn text(value: String) -> glui.Node(msg) {
  glui.text(value)
  |> glui.style([
    s.text_px(14),
    s.line_height(145),
    s.text_token("text"),
    s.align_left(),
  ])
}

pub fn muted(value: String) -> glui.Node(msg) {
  text(value) |> glui.style([s.text_px(13), s.text_token("muted")])
}

pub fn heading(value: String, level: Int) -> glui.Node(msg) {
  let size = case level {
    1 -> 24
    2 -> 18
    _ -> 15
  }
  text(value)
  |> glui.attr("role", "heading")
  |> glui.attr("a11y_level", int.to_string(int.clamp(level, 1, 6)))
  |> glui.label(value)
  |> glui.style([s.text_px(size), s.weight(600), s.line_height(130)])
}

pub fn label(value: String) -> glui.Node(msg) {
  text(value)
  |> glui.attr("role", "label")
  |> glui.style([s.text_px(13), s.weight(600)])
}

pub fn control(
  node: glui.Node(msg),
  id: String,
  role: String,
  title: String,
  disabled: Bool,
) -> glui.Node(msg) {
  node
  |> glui.attr("id", id)
  |> glui.attr("role", role)
  |> glui.label(title)
  |> glui.attr("tab_index", "0")
  |> glui.disabled(disabled)
}

pub fn focus_ring() -> s.Style {
  s.focus_visible([s.ring_token(2, 2, "focus_ring")])
}

pub fn progress(title: String, value: Int) -> glui.Node(msg) {
  let percent = int.clamp(value, 0, 100)
  row([
    glui.row([])
    |> glui.style([
      s.w_percent(percent),
      s.h(2),
      s.bg_token("accent"),
      s.rounded_px(4),
    ]),
  ])
  |> glui.attr("role", "progressbar")
  |> glui.attr("a11y_value", int.to_string(percent))
  |> glui.attr("a11y_min", "0")
  |> glui.attr("a11y_max", "100")
  |> glui.label(title)
  |> glui.style([
    s.w_percent(100),
    s.h(2),
    s.gap(0),
    s.rounded_px(4),
    s.bg_token("disabled"),
  ])
}

pub fn spinner(title: String, phase: Int) -> glui.Node(msg) {
  let arc =
    canvas.path(Point(20.0, 11.0), [
      CubicTo(Point(20.0, 15.97), Point(15.97, 20.0), Point(11.0, 20.0)),
      CubicTo(Point(6.03, 20.0), Point(2.0, 15.97), Point(2.0, 11.0)),
      CubicTo(Point(2.0, 6.03), Point(6.03, 2.0), Point(11.0, 2.0)),
    ])
  glui.row([])
  |> canvas.draw(canvas.Logical, [
    canvas.stroke(
      arc,
      canvas.StrokeStyle(2.5, canvas.RoundCap, canvas.RoundJoin),
      canvas.Solid(canvas.rgb(0x238d79)),
    ),
  ])
  |> glui.attr("role", "status")
  |> glui.label(title)
  |> glui.style([s.w_px(22), s.h_px(22), s.rotate(phase % 8 * 45)])
}

pub fn image(source: String, description: String) -> glui.Node(msg) {
  glui.column([])
  |> glui.attr("role", "img")
  |> glui.label(description)
  |> glui.attr("image", source)
  |> glui.style([
    s.w_percent(100),
    s.aspect(30, 13),
    s.rounded_px(8),
    s.border_px_token(1, "border_subtle"),
  ])
}

pub fn icon(name: String, description: String) -> glui.Node(msg) {
  glui.column([])
  |> glui.attr("role", case description {
    "" -> "presentation"
    _ -> "img"
  })
  |> glui.label(description)
  |> glui.attr("image", "icon:" <> name)
  |> glui.style([s.w(5), s.h(5)])
}

pub fn avatar(initials: String, name: String) -> glui.Node(msg) {
  row([
    text(initials)
    |> glui.style([s.bold(), s.text_token("accent"), s.align_center()]),
  ])
  |> glui.attr("role", "img")
  |> glui.label(name)
  |> glui.style([
    s.w(11),
    s.h(11),
    s.rounded_px(22),
    s.bg_token("selected_surface"),
    s.center(),
  ])
}

pub fn divider() -> glui.Node(msg) {
  glui.row([])
  |> glui.attr("role", "separator")
  |> glui.style([s.w_percent(100), s.h_px(1), s.bg_token("border_subtle")])
}

/// A bordered section for fixed workspace columns on the same plane.
pub fn section(children: List(glui.Node(msg))) -> glui.Node(msg) {
  column(children)
  |> glui.style([
    s.p(5),
    s.rounded_px(12),
    s.bg_token("panel"),
    s.border_px_token(1, "border_subtle"),
  ])
}

pub fn card(children: List(glui.Node(msg))) -> glui.Node(msg) {
  section(children) |> glui.style([s.shadow_sm()])
}

pub fn panel(children: List(glui.Node(msg))) -> glui.Node(msg) {
  column(children)
  |> glui.style([
    s.p(4),
    s.rounded_px(10),
    s.bg_token("subtle"),
    s.border_px_token(1, "border_subtle"),
  ])
}

pub fn scroll_area(
  title: String,
  height: Int,
  children: List(glui.Node(msg)),
) -> glui.Node(msg) {
  column(children)
  |> glui.attr("role", "region")
  |> glui.label(title)
  |> glui.attr("tab_index", "0")
  |> glui.style([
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
