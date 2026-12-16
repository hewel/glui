import glui
import glui/headless/checkbox
import glui/headless/part

pub fn root(
  id: String,
  pressed: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
) -> part.Decorator(msg) {
  let state = case pressed {
    True -> glui.Checked
    False -> glui.Unchecked
  }
  root_state(id, state, disabled, fn(next) { on_change(checkbox.is_checked(next)) })
}

/// A mixed toggle becomes pressed on activation.
pub fn root_state(
  id: String,
  pressed: glui.CheckState,
  disabled: Bool,
  on_change: fn(glui.CheckState) -> msg,
) -> part.Decorator(msg) {
  fn(node) {
    let node =
      node
      |> glui.id(id)
      |> glui.role("button")
      |> glui.pressed(pressed)
      |> glui.disabled(disabled)
    case disabled {
      True -> node
      False ->
        glui.listen(node, "click", False, fn(_) {
          #(on_change(checkbox.next_state(pressed)), True)
        })
    }
  }
}
