import gleam/int
import gleam/list
import glui/style.{type Style}

pub type Attribute {
  Attribute(String, String)
}

pub type Node(msg) {
  Column(List(Node(msg)))
  Row(List(Node(msg)))
  Text(String)
  Button(String)
  OnClick(Node(msg), msg)
  Styled(Node(msg), List(Style))
  Input(String, String, fn(String) -> msg, msg)
  Keyed(List(#(String, fn() -> Node(msg))))
  Decorated(Node(msg), Attribute)
  Handle(Node(msg), String, Bool, fn(String) -> #(msg, Bool))
}

pub fn style(node: Node(msg), styles: List(Style)) -> Node(msg) {
  Styled(node, styles)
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
  keyed_list_by(items, fn(item) { int.to_string(key(item)) }, render)
}

/// Like `keyed_list`, but uses exact string keys without hashing or parsing.
pub fn keyed_list_by(
  items items: List(item),
  key key: fn(item) -> String,
  render render: fn(item) -> Node(msg),
) -> Node(msg) {
  Keyed(list.map(items, fn(item) { #(key(item), fn() { render(item) }) }))
}

pub fn attr(node: Node(msg), key: String, value: String) -> Node(msg) {
  Decorated(node, Attribute(key, value))
}

pub fn id(node: Node(msg), value: String) -> Node(msg) {
  attr(node, "id", value)
}

pub fn role(node: Node(msg), value: String) -> Node(msg) {
  attr(node, "role", value)
}

pub fn label(node: Node(msg), value: String) -> Node(msg) {
  attr(node, "label", value)
}

pub fn mode(node: Node(msg), value: String) -> Node(msg) {
  attr(node, "mode", value)
}

pub fn scope(node: Node(msg), value: String) -> Node(msg) {
  attr(node, "scope", value)
}

pub fn tab_index(node: Node(msg), value: Int) -> Node(msg) {
  attr(node, "tab_index", int.to_string(value))
}

fn flag(node: Node(msg), key: String, value: Bool) -> Node(msg) {
  attr(node, key, case value {
    True -> "true"
    False -> "false"
  })
}

pub fn disabled(node: Node(msg), value: Bool) -> Node(msg) {
  flag(node, "disabled", value)
}

pub fn checked(node: Node(msg), value: Bool) -> Node(msg) {
  flag(node, "checked", value)
}

pub fn selected(node: Node(msg), value: Bool) -> Node(msg) {
  flag(node, "selected", value)
}

pub fn invalid(node: Node(msg), value: Bool) -> Node(msg) {
  flag(node, "invalid", value)
}

pub fn focus(node: Node(msg), value: Bool) -> Node(msg) {
  flag(node, "focus", value)
}

pub fn modal(node: Node(msg), value: Bool) -> Node(msg) {
  flag(node, "modal", value)
}

/// Keep the window open if this condition is still true after close handlers
/// and pending storage callbacks, e.g. a save failed and needs a user decision.
pub fn prevent_close(node: Node(msg), value: Bool) -> Node(msg) {
  flag(node, "prevent_close", value)
}

/// Capture visits ancestors first. Returning True stops propagation and the default action.
pub fn listen(
  node: Node(msg),
  name: String,
  capture: Bool,
  handler: fn(String) -> #(msg, Bool),
) -> Node(msg) {
  Handle(node, name, capture, handler)
}

pub fn on(
  node: Node(msg),
  name: String,
  handler: fn(String) -> msg,
) -> Node(msg) {
  listen(node, name, False, fn(data) { #(handler(data), False) })
}

/// Lift all events from a child view into its parent's message type.
pub fn map(node: Node(a), lift: fn(a) -> b) -> Node(b) {
  let child = fn(n) { map(n, lift) }
  case node {
    Column(nodes) -> Column(list.map(nodes, child))
    Row(nodes) -> Row(list.map(nodes, child))
    Text(value) -> Text(value)
    Button(value) -> Button(value)
    OnClick(n, message) -> OnClick(child(n), lift(message))
    Styled(n, styles) -> Styled(child(n), styles)
    Input(value, hint, change, submit) ->
      Input(value, hint, fn(text) { lift(change(text)) }, lift(submit))
    Keyed(items) ->
      Keyed(
        list.map(items, fn(pair) {
          let #(key, render) = pair
          #(key, fn() { child(render()) })
        }),
      )
    Decorated(n, attribute) -> Decorated(child(n), attribute)
    Handle(n, name, capture, handler) ->
      Handle(child(n), name, capture, fn(data) {
        let #(msg, stop) = handler(data)
        #(lift(msg), stop)
      })
  }
}
