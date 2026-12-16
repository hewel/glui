import glui.{type Node}
import glui/headless/switch as headless
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    root: List(Style),
    track: List(Style),
    thumb: List(Style),
    label: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles(root: [], track: [], thumb: [], label: [])
}

pub fn switch(
  id: String,
  label: String,
  checked: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
) -> Node(msg) {
  switch_with(id, label, checked, disabled, on_change, styles())
}

pub fn switch_with(
  id: String,
  label: String,
  checked: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
  styles: Styles,
) -> Node(msg) {
  let caption =
    glui.style(glui.text(label), [
      s.align_left(),
      s.text_wrap(),
      s.min_w(0),
      s.shrink(),
      s.text_px(t.text_px(t.TextSm)),
      s.weight(t.weight_value(t.Medium)),
      ..styles.label
    ])
  switch_content(id, checked, disabled, on_change, [caption], styles)
}

pub fn switch_content(
  id: String,
  checked: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
  content: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let position = case checked {
    True -> s.end()
    False -> s.start()
  }
  render(id, checked, disabled, on_change, content, styles, position)
}

pub fn switch_animated(
  id: String,
  checked: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
) -> Node(msg) {
  switch_animated_content(id, checked, disabled, on_change, [], styles())
}

pub fn switch_animated_content(
  id: String,
  checked: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
  content: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let offset = case checked {
    True -> 14
    False -> 0
  }
  let animated =
    Styles(
      ..styles,
      track: [s.transition(m.Background, over: t.feedback), ..styles.track],
      thumb: [
        s.translate_inline(offset),
        s.transition(m.Translate, over: t.toggle),
        ..styles.thumb
      ],
    )
  render(id, checked, disabled, on_change, content, animated, s.start())
}

fn render(
  id: String,
  checked: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
  content: List(Node(msg)),
  styles: Styles,
  position: Style,
) -> Node(msg) {
  let color = case checked {
    True -> t.Primary
    False -> t.Input
  }
  // 18px track + 14px thumb + 2px inset keep top/bottom physical gaps equal
  // across 1.0x, 1.25x, 1.5x, 1.75x, and 2.0x scaling under Taffy rounding.
  let thumb =
    glui.column([])
    |> glui.style([
      t.rounded(t.RadiusFull),
      t.bg(t.Thumb),
      s.w_px(14),
      s.h_px(14),
      ..styles.thumb
    ])
  let track =
    glui.row([thumb])
    |> glui.style([
      s.items_center(),
      t.rounded(t.RadiusFull),
      t.bg(color),
      position,
      s.w_px(32),
      s.h_px(18),
      s.padding(2, 2, 2, 2),
      ..styles.track
    ])
  let decorate = headless.root(id, checked, disabled, on_change)
  glui.row([track, ..content])
  |> glui.style([
    s.start(),
    s.items_center(),
    t.gap(t.Space2),
    t.rounded(t.RadiusXs),
    t.corners(),
    s.min_h(10),
    t.focus_visible(),
    s.disabled([s.opacity(50)]),
    ..styles.root
  ])
  |> decorate
}
