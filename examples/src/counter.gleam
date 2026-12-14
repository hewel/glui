import gleam/int
import lusx
import lusx/style as s
import ui

pub const window = #("Gleam · Counter", 420, 300)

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

pub fn view(model: Model) -> ui.Node(Msg) {
  ui.column([
    ui.text("计数器")
      |> lusx.inline([s.text_px(18), s.text_color(0xc3c6cf)]),
    ui.text(int.to_string(model.count))
      |> lusx.inline([s.text_px(80), s.text_color(0xe2e2e9), s.h(26)]),
    ui.row([
      ui.button("减少")
        |> ui.on_click(Decrement)
        |> lusx.inline([
          s.w(25),
          s.h(12),
          s.rounded_px(16),
          s.text_px(16),
          s.text_color(0xe2e2e9),
          s.bg(0x3c4759),
          s.hover([s.bg(0x515f75)]),
        ]),
      ui.button("归零")
        |> ui.on_click(Reset)
        |> lusx.inline([
          s.w(25),
          s.h(12),
          s.rounded_px(16),
          s.text_px(16),
          s.text_color(0xe2e2e9),
          s.bg(0x3c4759),
          s.hover([s.bg(0x515f75)]),
        ]),
      ui.button("增加")
        |> ui.on_click(Increment)
        |> lusx.inline([
          s.w(25),
          s.h(12),
          s.rounded_px(16),
          s.text_px(16),
          s.text_color(0x08305f),
          s.bg(0xa6c8ff),
          s.hover([s.bg(0xc3dbff)]),
        ]),
    ])
      |> lusx.inline([s.gap(3)]),
  ])
  |> lusx.inline([s.p(6), s.gap(5), s.bg(0x111318)])
}
