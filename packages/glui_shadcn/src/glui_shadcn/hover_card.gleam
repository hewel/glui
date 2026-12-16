import glui.{type Node}
import glui/headless/tooltip as h_tooltip
import glui/style.{type Style} as s
import glui_shadcn/popover

pub type Styles {
  Styles(content: List(Style))
}

pub fn styles() -> Styles {
  Styles([])
}

pub fn attach(
  parts: h_tooltip.Parts(msg),
  trigger: Node(msg),
  children: List(Node(msg)),
) -> Node(msg) {
  attach_with(parts, trigger, children, styles())
}

pub fn attach_with(
  parts: h_tooltip.Parts(msg),
  trigger: Node(msg),
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let opener = h_tooltip.trigger(parts)(trigger)
  case h_tooltip.parts_mounted(parts) {
    False -> glui.column([opener])
    True ->
      glui.column([
        opener,
        h_tooltip.content(parts)(popover.card(children, styles.content)),
      ])
  }
  |> glui.style([s.items_start(), s.start()])
}
