import gleam/list
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/tokens as t

pub fn compose(
  base: List(Style),
  variant: List(Style),
  size: List(Style),
  interactive: List(Style),
  overrides: List(Style),
) -> List(Style) {
  let states = list.append(interactive, overrides)
  let sized = list.append(size, states)
  list.append(base, list.append(variant, sized))
}

pub fn chrome() -> List(Style) {
  [
    s.flex_row(),
    s.items_center(),
    s.center(),
    t.gap(t.Space2),
    t.rounded(t.RadiusMd),
    t.corners(),
  ]
}

pub fn sizing(size: t.Size) -> List(Style) {
  let inset = case size {
    t.Xs -> t.Space2
    t.Sm -> t.Space3
    t.Md -> t.Space4
    t.Lg -> t.Space5
  }
  [s.h_px(t.control_height(size)), t.padding_x(inset)]
}

pub fn disabled() -> Style {
  s.disabled([t.bg(t.Disabled), t.text(t.DisabledInk)])
}

pub fn feedback() -> Style {
  s.transitions(
    [m.Background, m.TextColor, m.BorderColor, m.InnerBorderColor, m.Opacity],
    over: t.feedback,
  )
}

pub fn press() -> List(Style) {
  [s.transition(m.Scale, over: t.press), s.active([s.scale(97)])]
}

pub fn interactions() -> List(Style) {
  [t.focus_visible(), disabled(), feedback()]
}
