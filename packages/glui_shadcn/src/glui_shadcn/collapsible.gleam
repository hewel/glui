import gleam/list
import glui.{type Node}
import glui/headless/collapsible as headless
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Styles {
  Styles(root: List(Style), trigger: List(Style), content: List(Style))
}

pub fn styles() -> Styles {
  Styles(root: [], trigger: [], content: [])
}

pub fn trigger(
  id: String,
  open: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
  content: List(Node(msg)),
) -> Node(msg) {
  trigger_with(id, open, disabled, on_change, content, styles())
}

pub fn trigger_with(
  id: String,
  open: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
  content: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let angle = case open {
    True -> 180
    False -> 0
  }
  let chevron =
    glui.column([])
    |> glui.attr("image", "icon:chevron_down")
    |> glui.style([
      t.text(t.MutedForeground),
      s.w_px(16),
      s.h_px(16),
      s.rotate(angle),
      s.transition(m.Rotate, over: t.toggle),
    ])
  let row =
    glui.row(list.append(content, [chevron]))
    |> glui.style(control.compose(
      [
        s.w_percent(100),
        s.min_w(0),
        s.items_center(),
        s.between(),
        t.gap(t.Space2),
        t.rounded(t.RadiusSm),
        t.corners(),
        s.text_px(t.text_px(t.TextSm)),
        s.weight(t.weight_value(t.Medium)),
      ],
      [],
      [s.min_h(10), t.padding_x(t.Space2)],
      [s.hover([t.bg(t.Accent)]), ..control.interactions()],
      styles.trigger,
    ))
  headless.trigger(id, open, disabled, on_change)(row)
}

pub fn content(id: String, open: Bool, children: List(Node(msg))) -> Node(msg) {
  content_with(id, open, children, styles())
}

pub fn content_with(
  id: String,
  open: Bool,
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let body =
    glui.column(children)
    |> glui.style([
      s.stretch(),
      s.start(),
      s.w_percent(100),
      t.gap(t.Space2),
      t.padding_x(t.Space2),
      s.collapse(open: open, over: t.enter),
      ..styles.content
    ])
    |> glui.inert(!open)
  headless.content(id, open)(body)
}

pub fn collapsible(
  id: String,
  title: String,
  open: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
  body: List(Node(msg)),
) -> Node(msg) {
  collapsible_with(id, title, open, disabled, on_change, body, styles())
}

pub fn collapsible_with(
  id: String,
  title: String,
  open: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
  body: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let caption =
    glui.text(title) |> glui.style([s.align_left(), s.min_w(0), s.shrink()])
  glui.column([
    trigger_with(id, open, disabled, on_change, [caption], styles),
    content_with(id, open, body, styles),
  ])
  |> glui.style([s.stretch(), s.start(), s.w_percent(100), ..styles.root])
}
