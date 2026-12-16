import glui
import glui/style as s
import glui_shadcn/button

pub fn quiet(label: String, message: msg, width: Int) -> glui.Node(msg) {
  button.ghost(label, message)
  |> compact(width)
  |> glui.style([s.text_token("muted"), s.hover([s.text_token("text")])])
}

pub fn text_action(label: String, message: msg, width: Int) -> glui.Node(msg) {
  glui.button(label)
  |> glui.on_click(message)
  |> glui.style([
    s.w(width),
    s.h_px(32),
    s.px(0),
    s.text_px(13),
    s.nowrap(),
    s.rounded_px(4),
    s.text_token("muted"),
    s.hover([s.text_token("text")]),
    s.active([s.text_token("accent")]),
    s.focus_visible([s.ring_token(2, 3, "focus_ring")]),
    s.disabled([s.text_token("disabled_ink")]),
  ])
}

pub fn compact(node: glui.Node(msg), width: Int) -> glui.Node(msg) {
  node
  |> glui.style([
    s.w(width),
    s.h_px(32),
    s.px(2),
    s.text_px(13),
    s.rounded_px(7),
  ])
}
