//// Wire encoding shared by components and the public overlay builders.

import gleam/int
import glui

fn flag(value: Bool) -> String {
  case value {
    True -> "true"
    False -> "false"
  }
}

pub fn parent(node: glui.Node(msg)) -> glui.Node(msg) {
  attach(node, "parent", "bottom", "start", 8, 8, True, True)
}

pub fn attach(
  node: glui.Node(msg),
  target: String,
  side: String,
  align: String,
  gap: Int,
  padding: Int,
  flip: Bool,
  shift: Bool,
) -> glui.Node(msg) {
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
