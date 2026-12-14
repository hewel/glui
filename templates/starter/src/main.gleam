import gleam/int
import glui/style as s
import glui

pub const window = #("Glui · Counter", 420, 300)

pub type Model {
  Model(count: Int)
}

pub type Msg {
  Decrement
  Increment
  Reset
}

pub fn init() -> Model {
  Model(0)
}

pub fn update(model: Model, message: Msg) -> Model {
  case message {
    Decrement -> Model(model.count - 1)
    Increment -> Model(model.count + 1)
    Reset -> init()
  }
}

pub fn view(model: Model) -> glui.Node(Msg) {
  glui.column([
    glui.text("计数器")
      |> glui.style([s.text_px(18), s.text_color(0xc3c6cf)]),
    glui.text(int.to_string(model.count))
      |> glui.style([s.text_px(80), s.text_color(0xe2e2e9), s.h(26)]),
    glui.row([
      glui.button("减少")
        |> glui.on_click(Decrement)
        |> glui.style([
          s.w(25),
          s.h(12),
          s.rounded_px(16),
          s.text_px(16),
          s.text_color(0xe2e2e9),
          s.bg(0x3c4759),
          s.hover([s.bg(0x515f75)]),
        ]),
      glui.button("归零")
        |> glui.on_click(Reset)
        |> glui.style([
          s.w(25),
          s.h(12),
          s.rounded_px(16),
          s.text_px(16),
          s.text_color(0xe2e2e9),
          s.bg(0x3c4759),
          s.hover([s.bg(0x515f75)]),
        ]),
      glui.button("增加")
        |> glui.on_click(Increment)
        |> glui.style([
          s.w(25),
          s.h(12),
          s.rounded_px(16),
          s.text_px(16),
          s.text_color(0x08305f),
          s.bg(0xa6c8ff),
          s.hover([s.bg(0xc3dbff)]),
        ]),
    ])
      |> glui.style([s.gap(3)]),
  ])
  |> glui.style([s.p(6), s.gap(5), s.bg(0x111318)])
}
