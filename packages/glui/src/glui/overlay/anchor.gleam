//// Compatibility helpers for callers of the original string-based API.

import glui
import glui/anchor

pub fn parent(node: glui.Node(msg)) -> glui.Node(msg) {
  anchor.position(node, anchor.Parent, anchor.placement(anchor.Bottom))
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
  anchor.encode(node, target, side, align, gap, padding, flip, shift)
}
