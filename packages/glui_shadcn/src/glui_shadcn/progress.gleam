import gleam/int
import glui.{type Node}
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/tokens as t

pub type Styles {
  Styles(root: List(Style), track: List(Style), indicator: List(Style))
}

pub fn styles() -> Styles {
  Styles([], [], [])
}

pub fn progress(value: Int, max: Int, label: String) -> Node(msg) {
  progress_with(value, max, label, styles())
}

/// A nonpositive maximum represents an empty bar with a safe range of 0..1.
pub fn progress_with(
  value: Int,
  max: Int,
  label: String,
  styles: Styles,
) -> Node(msg) {
  let value = int.clamp(value, 0, int.max(0, max))
  let max = int.max(1, max)
  let percent = value * 100 / max
  let indicator =
    glui.row([])
    |> glui.style([
      t.bg(t.Primary),
      s.transition(m.Background, over: t.feedback),
      s.transition(m.Translate, over: t.enter),
      t.rounded(t.RadiusFull),
      s.h_percent(100),
      s.w_percent(100),
      s.translate_inline_percent(percent - 100),
      ..styles.indicator
    ])
  let track =
    glui.row([indicator])
    |> glui.style([
      s.start(),
      s.items_center(),
      t.bg(t.Muted),
      t.rounded(t.RadiusFull),
      s.clip(),
      s.w_percent(100),
      s.h_px(t.space_px(t.Space2)),
      ..styles.track
    ])
  glui.column([track])
  |> glui.role("progressbar")
  |> glui.label(label)
  |> glui.attr("a11y_value", int.to_string(value))
  |> glui.attr("a11y_min", "0")
  |> glui.attr("a11y_max", int.to_string(max))
  |> glui.style([s.stretch(), s.start(), s.w_percent(100), ..styles.root])
}
