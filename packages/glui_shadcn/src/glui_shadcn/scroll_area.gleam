import glui.{type Node}
import glui/style.{type Style} as s
import glui_shadcn/tokens as t

pub type Styles {
  Styles(root: List(Style), viewport: List(Style))
}

pub fn styles() -> Styles {
  Styles([], [])
}

pub fn bordered() -> Styles {
  Styles([t.border(t.BorderSubtle), t.rounded(t.RadiusMd), t.corners()], [])
}

pub fn scroll_area(id: String, children: List(Node(msg))) -> Node(msg) {
  scroll_area_with(id, children, styles())
}

pub fn scroll_area_with(
  id: String,
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let viewport =
    glui.column(children)
    |> glui.style([
      s.stretch(),
      s.start(),
      s.w_percent(100),
      s.min_w(0),
      ..styles.viewport
    ])
  glui.column([viewport])
  |> glui.id(id)
  |> glui.style([
    s.stretch(),
    s.start(),
    s.w_percent(100),
    s.min_w(0),
    s.scroll(),
    ..styles.root
  ])
}
