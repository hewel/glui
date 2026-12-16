//// Place a floating node relative to a trigger in the current viewport.

import gleam/int
import glui

pub type Target {
  Parent
  Id(String)
}

pub type Side {
  Top
  Right
  Bottom
  Left
}

pub type Align {
  Start
  Center
  End
}

/// Keep the natural width, match the trigger, or use it as a minimum.
pub type Width {
  Intrinsic
  Match
  AtLeast
}

pub type Placement {
  Placement(
    side: Side,
    align: Align,
    gap: Int,
    padding: Int,
    flip: Bool,
    shift: Bool,
    width: Width,
    max_available_height: Bool,
  )
}

pub fn placement(side: Side) -> Placement {
  Placement(side, Start, 8, 8, True, True, Intrinsic, False)
}

pub fn align(p: Placement, value: Align) -> Placement {
  Placement(..p, align: value)
}

pub fn gap(p: Placement, value: Int) -> Placement {
  Placement(..p, gap: value)
}

pub fn padding(p: Placement, value: Int) -> Placement {
  Placement(..p, padding: value)
}

pub fn flip(p: Placement, value: Bool) -> Placement {
  Placement(..p, flip: value)
}

pub fn shift(p: Placement, value: Bool) -> Placement {
  Placement(..p, shift: value)
}

pub fn width(p: Placement, value: Width) -> Placement {
  Placement(..p, width: value)
}

/// Limit height to the space on the chosen side after flipping.
pub fn max_available_height(p: Placement, value: Bool) -> Placement {
  Placement(..p, max_available_height: value)
}

pub fn attach(
  node: glui.Node(m),
  target: Target,
  placement: Placement,
) -> glui.Node(m) {
  let width = case placement.width {
    Intrinsic -> "intrinsic"
    Match -> "match"
    AtLeast -> "at_least"
  }
  node
  |> position(target, placement)
  |> glui.attr("anchor_width", width)
  |> glui.attr(
    "anchor_max_available_height",
    flag(placement.max_available_height),
  )
}

fn flag(value: Bool) -> String {
  case value {
    True -> "true"
    False -> "false"
  }
}

@internal
pub fn position(
  node: glui.Node(m),
  target: Target,
  p: Placement,
) -> glui.Node(m) {
  let side = case p.side {
    Top -> "top"
    Right -> "right"
    Bottom -> "bottom"
    Left -> "left"
  }
  let align = case p.align {
    Start -> "start"
    Center -> "center"
    End -> "end"
  }
  let target = case target {
    Parent -> "parent"
    Id(id) -> "id:" <> id
  }
  encode(node, target, side, align, p.gap, p.padding, p.flip, p.shift)
}

@internal
pub fn encode(
  node: glui.Node(m),
  target: String,
  side: String,
  align: String,
  gap: Int,
  padding: Int,
  flip: Bool,
  shift: Bool,
) -> glui.Node(m) {
  glui.attr(
    node,
    "anchor",
    side
      <> ","
      <> align
      <> ","
      <> int.to_string(gap)
      <> ","
      <> int.to_string(padding)
      <> ","
      <> flag(flip)
      <> ","
      <> flag(shift)
      <> ","
      <> target,
  )
}
