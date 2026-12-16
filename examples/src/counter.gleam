import gleam/int
import glui
import glui/style as s
import glui_shadcn/button
import glui_shadcn/theme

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
    glui.text("Counter") |> glui.style([s.text_token("muted")]),
    glui.text(int.to_string(model.count))
      |> glui.style([s.text_px(72), s.bold(), s.tabular_nums(), s.h(24)]),
    glui.row([
      button.outline("Decrement", Decrement),
      button.secondary("Reset", Reset),
      button.button("Increment", Increment),
    ])
      |> glui.style([s.gap(2)]),
  ])
  |> glui.style([
    theme.light(),
    s.w_percent(100),
    s.h_percent(100),
    s.center(),
    s.items_center(),
    s.gap(4),
    s.bg_token("surface"),
    s.text_token("text"),
    ..theme.apply_palette(theme.neutral_light())
  ])
}
