import gleam/list
import glui

pub type Model {
  Model(count: Int, swapped: Bool)
}

pub type Msg {
  Resize(Int)
  Swap
}

pub fn init() {
  Model(0, False)
}

pub fn update(m: Model, msg: Msg) {
  case msg {
    Resize(count) -> Model(..m, count: count)
    Swap -> Model(..m, swapped: !m.swapped)
  }
}

fn editor(id) {
  glui.input("same", placeholder: "", on_change: fn(_) { Swap }, submit: Swap)
  |> glui.id(id)
}

pub fn view(m: Model) {
  let tail = case m.count {
    0 -> []
    1 -> [glui.text("a")]
    _ -> [glui.text("a"), glui.text("b")]
  }
  let first = case m.swapped {
    False -> "editor-A"
    True -> "editor-B"
  }
  let second = case m.swapped {
    False -> "editor-B"
    True -> "editor-A"
  }
  glui.column([
    glui.row([glui.text("prefix"), ..tail]),
    glui.row(tail),
    glui.row(tail),
    glui.row(list.append(tail, tail)),
    glui.text("anonymous"),
    glui.text("anonymous"),
    glui.row([editor(first), editor(second), ..tail]),
    glui.column([editor("single-" <> first), ..tail]),
    glui.button("empty") |> glui.on_click(Resize(0)),
    glui.button("one") |> glui.on_click(Resize(1)),
    glui.button("two") |> glui.on_click(Resize(2)),
    glui.button("swap") |> glui.on_click(Swap),
  ])
}
