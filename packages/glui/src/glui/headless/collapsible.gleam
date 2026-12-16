import glui
import glui/headless/part

pub fn trigger_id(id: String) -> String {
  part.id(id, "trigger")
}

pub fn content_id(id: String) -> String {
  part.id(id, "content")
}

pub fn trigger(
  id: String,
  open: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
) -> part.Decorator(msg) {
  fn(node) {
    let node =
      node
      |> glui.id(trigger_id(id))
      |> glui.role("button")
      |> glui.expanded(open)
      |> glui.controls([content_id(id)])
      |> glui.disabled(disabled)
    case disabled {
      True -> node
      False ->
        glui.listen(node, "click", False, fn(_) { #(on_change(!open), True) })
    }
  }
}

/// Keep the region mounted but hide it from assistive technology when closed.
pub fn content(id: String, open: Bool) -> part.Decorator(msg) {
  fn(node) {
    let node =
      node
      |> glui.id(content_id(id))
      |> glui.role("region")
      |> glui.labelled_by([trigger_id(id)])
    case open {
      True -> node
      False -> glui.attr(node, "a11y_hidden", "true")
    }
  }
}

pub fn content_if_open(
  id: String,
  open: Bool,
  node: glui.Node(msg),
) -> glui.Node(msg) {
  case open {
    True -> content(id, True)(node)
    False -> glui.column([])
  }
}
