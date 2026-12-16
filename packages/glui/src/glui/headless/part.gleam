import gleam/list
import glui

pub type Decorator(msg) =
  fn(glui.Node(msg)) -> glui.Node(msg)

pub fn id(base: String, suffix: String) -> String {
  base <> "-" <> suffix
}

pub fn item_id(base: String, key: String) -> String {
  base <> "-item-" <> key
}

pub fn compose(decorators: List(Decorator(msg))) -> Decorator(msg) {
  fn(node) {
    list.fold(decorators, node, fn(child, decorate) { decorate(child) })
  }
}

pub fn identity() -> Decorator(msg) {
  fn(node) { node }
}

pub fn when(cond: Bool, decorator: Decorator(msg)) -> Decorator(msg) {
  case cond {
    True -> decorator
    False -> identity()
  }
}
