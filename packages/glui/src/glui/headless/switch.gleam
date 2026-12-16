import glui
import glui/headless/part

pub fn root(
  id: String,
  checked: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
) -> part.Decorator(msg) {
  fn(node) {
    let node =
      node
      |> glui.id(id)
      |> glui.role("switch")
      |> glui.checked(checked)
      |> glui.disabled(disabled)
    case disabled {
      True -> node
      False ->
        glui.listen(node, "click", False, fn(_) { #(on_change(!checked), True) })
    }
  }
}
