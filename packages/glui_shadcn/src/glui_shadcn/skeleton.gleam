import gleam/int
import glui.{type Node}
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/tokens as t

pub type Styles {
  Styles(root: List(Style))
}

pub fn styles() -> Styles {
  Styles([])
}

pub fn skeleton(width_px: Int, height_px: Int) -> Node(msg) {
  skeleton_with(width_px, height_px, styles())
}

pub fn skeleton_with(
  width_px: Int,
  height_px: Int,
  styles: Styles,
) -> Node(msg) {
  surface(s.w_px(int.max(0, width_px)), height_px, t.RadiusMd, styles)
}

pub fn circle(size_px: Int) -> Node(msg) {
  circle_with(size_px, styles())
}

pub fn circle_with(size_px: Int, styles: Styles) -> Node(msg) {
  surface(s.w_px(int.max(0, size_px)), size_px, t.RadiusFull, styles)
}

pub fn line(width_percent: Int) -> Node(msg) {
  line_with(width_percent, styles())
}

pub fn line_with(width_percent: Int, styles: Styles) -> Node(msg) {
  surface(
    s.w_percent(int.clamp(width_percent, 0, 100)),
    t.space_px(t.Space4),
    t.RadiusSm,
    styles,
  )
}

fn surface(
  width: Style,
  height: Int,
  radius: t.Radius,
  styles: Styles,
) -> Node(msg) {
  let overrides = case radius {
    t.RadiusNone | t.RadiusFull -> styles.root
    _ -> [t.corners(), ..styles.root]
  }
  glui.column([])
  |> glui.attr("a11y_hidden", "true")
  |> glui.style([
    t.bg(t.Muted),
    width,
    s.h_px(int.max(0, height)),
    t.rounded(radius),
    s.animate(t.pulse(), playback: m.DecorativeLoop),
    ..overrides
  ])
}
