import glui
import glui/motion as m
import glui/style as s

pub const window = #("Glui · Queue", 360, 300)

pub type Msg {
  Reverse
}

pub fn init() -> Bool {
  False
}

pub fn update(reversed: Bool, _message: Msg) -> Bool {
  !reversed
}

fn track(id: Int) -> glui.Node(Msg) {
  let #(title, color) = case id {
    1 -> #("Morning tide", 0xBCE8DE)
    2 -> #("Open water", 0xC6DEFA)
    _ -> #("Last light", 0xFFD6AB)
  }
  glui.row([glui.text(title)])
  |> glui.style([
    s.h_px(52),
    s.px(4),
    s.items_center(),
    s.bg(color),
    s.rounded_px(8),
  ])
}

pub fn view(reversed: Bool) -> glui.Node(Msg) {
  let order = case reversed {
    True -> [3, 2, 1]
    False -> [1, 2, 3]
  }
  glui.column([
    glui.row([
      glui.text("Up next") |> glui.style([s.text_px(22), s.bold()]),
      glui.button("Reverse order")
        |> glui.id("reverse")
        |> glui.on_click(Reverse)
        |> glui.style([
          s.bg(0x193142),
          s.text_color(0xFFFFFF),
          s.rounded_px(8),
          s.px(4),
          s.h_px(40),
        ]),
    ])
      |> glui.style([s.between(), s.items_center()]),
    glui.keyed_list(order, fn(id) { id }, track)
      |> glui.style([s.gap(2), s.flip(over: m.Spring(220))]),
  ])
  |> glui.style([s.p(6), s.gap(5), s.bg(0xFAFAF7), s.text_color(0x193142)])
}
