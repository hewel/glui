import gleam/list
import lusx/style.{type Style}

pub type Node(msg) {
  Column(List(Node(msg)))
  Row(List(Node(msg)))
  Text(String)
  Button(String)
  OnClick(Node(msg), msg)
  Styled(Node(msg), List(Style))
  Input(String, String, fn(String) -> msg, msg)
  Keyed(List(#(Int, fn() -> Node(msg))))
}

pub fn column(children: List(Node(msg))) -> Node(msg) {
  Column(children)
}

pub fn row(children: List(Node(msg))) -> Node(msg) {
  Row(children)
}

pub fn text(value: String) -> Node(msg) {
  Text(value)
}

pub fn button(label: String) -> Node(msg) {
  Button(label)
}

pub fn on_click(node: Node(msg), message: msg) -> Node(msg) {
  OnClick(node, message)
}

pub fn input(
  value: String,
  placeholder hint: String,
  on_change change: fn(String) -> msg,
  submit submit: msg,
) -> Node(msg) {
  Input(value, hint, change, submit)
}

/// Keys must be unique among siblings. Defer rendering so unchanged rows can move intact.
pub fn keyed_list(
  items items: List(item),
  key key: fn(item) -> Int,
  render render: fn(item) -> Node(msg),
) -> Node(msg) {
  Keyed(list.map(items, fn(item) { #(key(item), fn() { render(item) }) }))
}
