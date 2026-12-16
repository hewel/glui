import gleam/list
import glui.{type Node}
import glui/headless/popover as h_popover
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/tokens as t

pub type Styles {
  Styles(content: List(Style))
}

pub fn styles() -> Styles {
  Styles([])
}

pub fn trigger(parts: h_popover.Parts(msg), node: Node(msg)) -> Node(msg) {
  h_popover.trigger(parts)(node)
}

pub fn close(parts: h_popover.Parts(msg), node: Node(msg)) -> Node(msg) {
  h_popover.close(parts)(node)
}

pub fn content(
  parts: h_popover.Parts(msg),
  children: List(Node(msg)),
) -> Node(msg) {
  content_with(parts, children, styles())
}

pub fn content_with(
  parts: h_popover.Parts(msg),
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  case h_popover.parts_mounted(parts) {
    False -> glui.column([])
    True -> h_popover.content(parts)(card(children, styles.content))
  }
}

/// Set exit to presence.AfterMotion to keep the card mounted during dismissal.
pub fn animated_content(
  parts: h_popover.Parts(msg),
  children: List(Node(msg)),
) -> Node(msg) {
  animated_content_with(parts, children, styles())
}

pub fn animated_content_with(
  parts: h_popover.Parts(msg),
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  case h_popover.parts_mounted(parts) {
    False -> glui.column([])
    True -> {
      let panel =
        card(children, [
          s.transform_origin(s.AnchorOrigin),
          s.enter_from(
            [m.opacity(0), m.scale(96), m.translate(0, -4)],
            over: t.enter,
          ),
          s.exit_to([m.opacity(0), m.scale(98)], over: t.exit),
          ..styles.content
        ])
      glui.column([panel])
      |> glui.style([s.start(), s.stretch()])
      |> h_popover.content(parts)()
    }
  }
}

pub fn popover(
  parts: h_popover.Parts(msg),
  trigger_node: Node(msg),
  body: List(Node(msg)),
) -> Node(msg) {
  let opener = trigger(parts, trigger_node)
  case h_popover.parts_mounted(parts) {
    False -> glui.column([opener])
    True -> glui.column([opener, content(parts, body)])
  }
  |> glui.style([s.items_start(), s.start()])
}

@internal
pub fn card(children: List(Node(msg)), overrides: List(Style)) -> Node(msg) {
  let base = [
    s.min_w(48),
    s.max_w(96),
    s.stretch(),
    s.start(),
    t.padding(t.Space4),
    t.gap(t.Space3),
    t.bg(t.Popover),
    t.text(t.PopoverForeground),
    t.border(t.Border),
    t.rounded(t.RadiusMd),
    t.corners(),
    ..t.elevation(t.ElevationMd)
  ]
  glui.style(glui.column(children), list.append(base, overrides))
}
