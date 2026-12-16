import glui
import glui/headless/part

/// Activating a mixed checkbox selects it rather than clearing it.
pub fn next_state(state: glui.CheckState) -> glui.CheckState {
  case state {
    glui.Unchecked | glui.Mixed -> glui.Checked
    glui.Checked -> glui.Unchecked
  }
}

pub fn is_checked(state: glui.CheckState) -> Bool {
  state == glui.Checked
}

pub fn is_mixed(state: glui.CheckState) -> Bool {
  state == glui.Mixed
}

pub fn root(
  id: String,
  checked: glui.CheckState,
  disabled: Bool,
  on_change: fn(glui.CheckState) -> msg,
) -> part.Decorator(msg) {
  fn(node) {
    let node =
      node
      |> glui.id(id)
      |> glui.role("checkbox")
      |> glui.checked_state(checked)
      |> glui.disabled(disabled)
    case disabled {
      True -> node
      False ->
        glui.listen(node, "click", False, fn(_) {
          #(on_change(next_state(checked)), True)
        })
    }
  }
}

pub fn root_bool(
  id: String,
  checked: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
) -> part.Decorator(msg) {
  let state = case checked {
    True -> glui.Checked
    False -> glui.Unchecked
  }
  root(id, state, disabled, fn(next) { on_change(is_checked(next)) })
}
