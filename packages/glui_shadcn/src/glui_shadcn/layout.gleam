import gleam/int
import glui.{type Node}
import glui/style as s

pub fn box(children: List(Node(msg))) -> Node(msg) {
  glui.column(children) |> glui.style([s.stretch(), s.start()])
}

pub fn row(children: List(Node(msg))) -> Node(msg) {
  glui.row(children) |> glui.style([s.items_center(), s.start()])
}

pub fn column(children: List(Node(msg))) -> Node(msg) {
  glui.column(children) |> glui.style([s.stretch(), s.start()])
}

pub fn grid(cols: Int, children: List(Node(msg))) -> Node(msg) {
  glui.column(children)
  |> glui.style([s.grid(int.max(1, cols)), s.w_percent(100)])
}

pub fn stack(children: List(Node(msg))) -> Node(msg) {
  glui.column(children) |> glui.style([s.stack()])
}

pub fn spacer() -> Node(msg) {
  glui.column([]) |> glui.style([s.grow()])
}

pub fn section(children: List(Node(msg))) -> Node(msg) {
  glui.column(children)
  |> glui.role("region")
  |> glui.style([s.stretch(), s.start(), s.w_percent(100)])
}

pub fn container(max_width_px: Int, children: List(Node(msg))) -> Node(msg) {
  glui.column(children)
  |> glui.style([
    s.stretch(),
    s.start(),
    s.w_percent(100),
    s.Property("max_width", max_width_px, 0, 0, 0),
  ])
}
