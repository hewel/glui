import gleam/list
import glui
import glui/data

pub fn main() {
  let rows = [#("a", 10), #("b", 20), #("c", 30)]
  let window = data.variable_viewport(rows, 13, 17)
  // b is clipped by three pixels; c starts exactly at the bottom edge.
  assert data.variable_visible(window) == #(1, 2)
  assert data.variable_visible(data.variable_scroll(window, 1)) == #(1, 3)
  assert data.variable_visible(data.variable_scroll(window, -4)) == #(0, 2)
  assert data.variable_visible(data.variable_scroll(window, 100)) == #(2, 3)
  assert data.variable_visible(data.variable_viewport([], 50, 10)) == #(0, 0)
  assert data.variable_visible(data.variable_viewport(rows, 10, 0)) == #(1, 1)

  let anchor = fn(items) {
    data.anchor_scroll(window, data.variable_viewport(items, 0, 17))
  }
  let prepended = anchor([#("before", 7), ..rows])
  assert data.variable_offset(prepended) == 20
  assert data.variable_visible(prepended) == #(2, 3)
  assert data.variable_offset(data.anchor_scroll(prepended, window)) == 13
  assert data.variable_offset(anchor([#("b", 20), #("c", 30)])) == 3
  assert data.variable_offset(anchor([#("a", 24), #("b", 20), #("c", 30)]))
    == 27
  assert data.variable_offset(anchor([#("a", 4), #("b", 20), #("c", 30)])) == 7
  assert data.variable_offset(anchor([#("a", 10), #("c", 30)])) == 13
  assert data.variable_offset(anchor([#("a", 10), #("b", 10)])) == 3

  let render = fn(_) { glui.text("same") }
  let wheel = fn(_) { Nil }
  let fixed = data.viewport(3, 0, 20, 10)
  let shifted = data.scroll(fixed, 10)
  assert keys(data.virtual_list("list", fixed, render, wheel)) == ["0", "1"]
  assert keys(data.virtual_list("list", shifted, render, wheel)) == ["1", "2"]
  let key = fn(i) {
    case i {
      1 -> "001"
      _ -> "1"
    }
  }
  assert keys(data.keyed_virtual_list("list", shifted, key, render, wheel))
    == ["001", "1"]
  assert keys(data.variable_virtual_list("list", prepended, render, wheel))
    == ["b"]
}

// Look through presentation and event wrappers to observe the mounted row keys.
fn keys(node: glui.Node(msg)) -> List(String) {
  case node {
    glui.Decorated(child, _)
    | glui.Styled(child, _)
    | glui.Handle(child, _, _, _)
    | glui.Column([child, ..]) -> keys(child)
    glui.Keyed(items) -> list.map(items, fn(item) { item.0 })
    _ -> panic as "expected keyed rows"
  }
}
