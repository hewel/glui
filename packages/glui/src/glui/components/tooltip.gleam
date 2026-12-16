import glui
import glui/components/primitives.{stack, text}
import glui/style as s

import glui/anchor
import glui/headless/disclosure

pub type TooltipState =
  disclosure.TooltipState

pub fn tooltip_state() -> TooltipState {
  disclosure.tooltip_state()
}

pub fn tooltip(
  trigger: glui.Node(msg),
  value: String,
  state: TooltipState,
  change: fn(TooltipState) -> msg,
) -> glui.Node(msg) {
  tooltip_with_placement(trigger, value, state, change, anchor.position(
    _,
    anchor.Parent,
    anchor.placement(anchor.Bottom),
  ))
}

pub fn tooltip_with_placement(
  trigger: glui.Node(msg),
  value: String,
  state: TooltipState,
  change: fn(TooltipState) -> msg,
  place: fn(glui.Node(msg)) -> glui.Node(msg),
) -> glui.Node(msg) {
  let visible = disclosure.visible(state)
  let send = fn(event) { change(disclosure.tooltip(state, event)) }
  let trigger =
    trigger
    |> glui.on("pointer_enter", fn(_) { send(disclosure.Hover(True)) })
    |> glui.on("pointer_leave", fn(_) { send(disclosure.Hover(False)) })
    |> glui.on("focus", fn(_) { send(disclosure.Focus(True)) })
    |> glui.on("blur", fn(_) { send(disclosure.Focus(False)) })
    |> glui.listen("key_down", False, fn(key) {
      case key {
        "Escape" if visible -> #(send(disclosure.Dismiss), True)
        _ -> #(change(state), False)
      }
    })
  let children = case visible {
    True -> [
      trigger,
      text(value)
        |> place
        |> glui.role(disclosure.role(disclosure.Tooltip))
        |> glui.label(value)
        |> glui.style([
          s.text_wrap(),
          s.text_token("text"),
          s.bg_token("elevated"),
          s.shadow_md(),
          s.shadow_md_contact(),
          s.border_px_token(1, "border_subtle"),
          s.text_px(13),
          s.px(3),
          s.py(2),
          s.rounded_px(8),
        ]),
    ]
    False -> [trigger]
  }
  stack(children) |> glui.style([s.overflow_visible(), s.items_start()])
}
