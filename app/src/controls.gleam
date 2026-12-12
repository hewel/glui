import lusx
import lusx/style as s
import ui

pub fn action(
  label: String,
  message: msg,
  width: Int,
  selected: Bool,
) -> ui.Node(msg) {
  let colors = case selected {
    True -> #(0x235c50, 0xffffff, 0x194b41)
    False -> #(0xe5ebe6, 0x2d4940, 0xd4dfd8)
  }
  ui.button(label)
  |> ui.on_click(message)
  |> lusx.inline([
    s.w(width),
    s.h(10),
    s.text_px(15),
    s.rounded_px(10),
    s.bg(colors.0),
    s.text_color(colors.1),
    s.hover([s.bg(colors.2)]),
  ])
}

pub fn quiet(label: String, message: msg, width: Int) -> ui.Node(msg) {
  ui.button(label)
  |> ui.on_click(message)
  |> lusx.inline([
    s.w(width),
    s.h(10),
    s.text_px(15),
    s.rounded_px(10),
    s.text_color(0x52655e),
    s.hover([s.bg(0xe1e9e3)]),
  ])
}
