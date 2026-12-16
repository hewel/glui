import gleam/int
import glui.{type Node}
import glui/style as s

pub fn box(children: List(Node(msg))) -> Node(msg) {
  glui.column(children)
}

pub fn row(children: List(Node(msg))) -> Node(msg) {
  glui.row(children)
}

pub fn column(children: List(Node(msg))) -> Node(msg) {
  glui.column(children)
}

pub fn grid(cols: Int, children: List(Node(msg))) -> Node(msg) {
  glui.column(children) |> glui.style([s.grid(int.max(1, cols))])
}

pub fn stack(children: List(Node(msg))) -> Node(msg) {
  glui.column(children) |> glui.style([s.stack()])
}

pub fn spacer() -> Node(msg) {
  glui.column([]) |> glui.style([s.grow()])
}

pub fn section(children: List(Node(msg))) -> Node(msg) {
  glui.column(children) |> glui.role("region")
}

pub fn container(max_width_px: Int, children: List(Node(msg))) -> Node(msg) {
  glui.column(children)
  |> glui.style([
    s.w_percent(100),
    s.Property("max_width", max_width_px, 0, 0, 0),
  ])
}
