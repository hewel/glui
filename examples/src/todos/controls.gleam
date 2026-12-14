import lusx
import lusx/style as s
import ui
import ui/components as c

pub fn action(
  label: String,
  message: msg,
  width: Int,
  primary: Bool,
) -> ui.Node(msg) {
  compact(label, message, width, case primary {
    True -> c.Primary
    False -> c.Secondary
  })
}

pub fn quiet(label: String, message: msg, width: Int) -> ui.Node(msg) {
  compact(label, message, width, c.Quiet)
}

pub fn text_action(label: String, message: msg, width: Int) -> ui.Node(msg) {
  ui.button(label)
  |> ui.on_click(message)
  |> lusx.inline([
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

fn compact(
  label: String,
  message: msg,
  width: Int,
  emphasis: c.Emphasis,
) -> ui.Node(msg) {
  ui.button(label)
  |> ui.on_click(message)
  |> lusx.inline(c.action_styles(emphasis))
  |> lusx.inline([
    s.w(width),
    s.h_px(32),
    s.px(2),
    s.text_px(13),
    s.rounded_px(7),
  ])
}
