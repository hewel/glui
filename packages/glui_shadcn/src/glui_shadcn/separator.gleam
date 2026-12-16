import glui.{type Node}
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Orientation {
  Horizontal
  Vertical
}

pub type Styles {
  Styles(root: List(Style))
}

pub fn styles() -> Styles {
  Styles(root: [])
}

pub fn separator() -> Node(msg) {
  separator_with(Horizontal, False, styles())
}

pub fn vertical() -> Node(msg) {
  separator_with(Vertical, False, styles())
}

pub fn separator_with(
  orientation: Orientation,
  decorative: Bool,
  styles: Styles,
) -> Node(msg) {
  let size = case orientation {
    Horizontal -> [s.w_percent(100), s.h_px(1)]
    Vertical -> [s.w_px(1), s.h_percent(100)]
  }
  let node = case decorative {
    True -> glui.row([]) |> glui.attr("a11y_hidden", "true")
    False -> glui.row([]) |> glui.role("separator")
  }
  glui.style(node, control.compose([t.bg(t.Border)], [], size, [], styles.root))
}
