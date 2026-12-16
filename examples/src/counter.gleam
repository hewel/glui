import gleam/int
import glui
import glui/style as s
import lui_theme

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
    glui.column([
      glui.text("计数器")
        |> glui.style([
          s.text_px(13),
          s.weight(500),
          s.text_color(lui_theme.muted_dark),
        ]),
      glui.text(int.to_string(model.count))
        |> glui.style([
          s.text_px(72),
          s.bold(),
          s.tabular_nums(),
          s.tracking(-25),
          s.text_color(lui_theme.ink_dark_fg),
          s.h(24),
        ]),
      glui.row([
        glui.button("减少")
          |> glui.on_click(Decrement)
          |> glui.style([
            s.w(24),
            s.h(10),
            s.rounded_px(6),
            s.text_px(14),
            s.weight(500),
            s.text_color(lui_theme.ink_dark_fg),
            s.bg(lui_theme.elevated_dark),
            s.border_rgba(1, 255, 255, 255, 34),
            s.hover([s.bg(lui_theme.border_dark)]),
          ]),
        glui.button("归零")
          |> glui.on_click(Reset)
          |> glui.style([
            s.w(24),
            s.h(10),
            s.rounded_px(6),
            s.text_px(14),
            s.weight(500),
            s.text_color(lui_theme.ink_dark_fg),
            s.bg(lui_theme.elevated_dark),
            s.border_rgba(1, 255, 255, 255, 34),
            s.hover([s.bg(lui_theme.border_dark)]),
          ]),
        glui.button("增加")
          |> glui.on_click(Increment)
          |> glui.style([
            s.w(24),
            s.h(10),
            s.rounded_px(6),
            s.text_px(14),
            s.weight(600),
            s.text_color(lui_theme.bg_dark),
            s.bg(lui_theme.ink_dark_fg),
            s.hover([s.bg(0xffffff)]),
          ]),
      ])
        |> glui.style([s.gap(2)]),
    ])
      |> glui.style([
        s.px(7),
        s.py(6),
        s.gap(4),
        s.items_center(),
        s.rounded_px(10),
        s.corners_continuous(),
        s.bg(lui_theme.panel_dark),
        s.border_rgba(1, 255, 255, 255, 26),
      ]),
  ])
  |> glui.style([
    s.w_percent(100),
    s.h_percent(100),
    s.p(5),
    s.center(),
    s.items_center(),
    s.bg(lui_theme.bg_dark),
  ])
}
