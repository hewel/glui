import gleam/int
import glui
import glui/style as s

pub type Model {
  Model(page: Int, value: String, tick: Int)
}

pub fn init() {
  Model(0, "home", 0)
}

pub fn update(m: Model, page: Int) {
  case page {
    -1 -> Model(..m, tick: m.tick + 1)
    _ -> Model(..m, page: page)
  }
}

fn opaque_arm(value: String) -> glui.Node(Int) {
  let assert False = value == "unreachable"
  glui.text("messages:" <> value)
}

fn content(m: Model) {
  let body = case m.page {
    0 -> glui.column([glui.text(m.value)])
    6 -> opaque_arm(m.value)
    _ -> glui.column([glui.text("empty")])
  }
  body
  |> glui.id("content-" <> int.to_string(m.page))
  |> glui.style([s.Gap(3)])
}

pub fn view(m: Model) {
  glui.column([
    content(m),
    glui.button("home") |> glui.on_click(0),
    glui.button("messages") |> glui.on_click(6),
    glui.button("one") |> glui.on_click(1),
    glui.button("two") |> glui.on_click(2),
    glui.button("tick") |> glui.on_click(-1),
  ])
}
