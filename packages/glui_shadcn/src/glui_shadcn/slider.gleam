import gleam/float
import gleam/int
import glui.{type Node}
import glui/headless/slider as headless
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    root: List(Style),
    track: List(Style),
    range: List(Style),
    thumb: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [])
}

const radius = 8

pub fn slider(
  id: String,
  label: String,
  range: headless.Range,
  value: Int,
  track_length: Int,
  disabled: Bool,
  on_change: fn(Int) -> msg,
) -> Node(msg) {
  slider_with(
    id,
    label,
    range,
    value,
    headless.Geometry(track_length, radius, glui.Horizontal, False),
    disabled,
    on_change,
    styles(),
  )
}

pub fn slider_with(
  id: String,
  label: String,
  range: headless.Range,
  value: Int,
  geometry: headless.Geometry,
  disabled: Bool,
  on_change: fn(Int) -> msg,
  styles: Styles,
) -> Node(msg) {
  let length = geometry.track_length
  let inset = int.clamp(geometry.thumb_inset, 0, int.max(0, length / 2))
  let travel = length - 2 * inset
  let fill = float.round(headless.percent(range, value) *. int.to_float(travel))
  let #(along, across, start, cross) = case geometry.orientation, geometry.rtl {
    glui.Horizontal, False -> #(s.w_px, s.h_px, s.left, s.top)
    glui.Horizontal, True -> #(s.w_px, s.h_px, s.right, s.top)
    glui.Vertical, _ -> #(s.h_px, s.w_px, s.bottom, s.left)
  }
  let bar =
    glui.column([])
    |> glui.style([
      s.absolute(),
      start(0),
      along(fill),
      across(6),
      t.rounded(t.RadiusFull),
      t.bg(t.Primary),
      ..styles.range
    ])
  let track =
    glui.column([bar])
    |> glui.style([
      s.absolute(),
      start(inset),
      cross(7),
      along(travel),
      across(6),
      t.rounded(t.RadiusFull),
      t.bg(t.Muted),
      ..styles.track
    ])
  let thumb =
    glui.column([])
    |> glui.style([
      s.absolute(),
      start(inset + fill - radius),
      cross(2),
      s.w_px(2 * radius),
      s.h_px(2 * radius),
      t.rounded(t.RadiusFull),
      t.border(t.Primary),
      t.bg(t.Thumb),
      s.shadow_xs(),
      s.transition(m.Scale, over: t.press),
      s.transition(m.Background, over: t.feedback),
      s.hover([s.scale(110)]),
      s.active([s.scale(95)]),
      ..styles.thumb
    ])
  let node =
    glui.column([track, thumb])
    |> glui.label(label)
    |> glui.style([
      s.relative(),
      along(length),
      across(20),
      t.rounded(t.RadiusFull),
      t.focus_visible(),
      s.disabled([s.opacity(50)]),
      ..styles.root
    ])
  headless.root(id, range, value, geometry, disabled, on_change)(node)
}
