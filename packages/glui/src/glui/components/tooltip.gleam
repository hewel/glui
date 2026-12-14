import glui/style as s
import glui
import glui/components/primitives.{stack, text}

pub opaque type TooltipState {
  TooltipState(hovered: Bool, focused: Bool, dismissed: Bool)
}

pub fn tooltip_state() -> TooltipState {
  TooltipState(False, False, False)
}

pub fn tooltip(
  trigger: glui.Node(msg),
  value: String,
  state: TooltipState,
  change: fn(TooltipState) -> msg,
) -> glui.Node(msg) {
  let visible = !state.dismissed && { state.hovered || state.focused }
  let trigger =
    trigger
    |> glui.on("pointer_enter", fn(_) {
      change(TooltipState(..state, hovered: True, dismissed: False))
    })
    |> glui.on("pointer_leave", fn(_) {
      change(TooltipState(..state, hovered: False))
    })
    |> glui.on("focus", fn(_) {
      change(TooltipState(..state, focused: True, dismissed: False))
    })
    |> glui.on("blur", fn(_) { change(TooltipState(..state, focused: False)) })
    |> glui.listen("key_down", False, fn(key) {
      case key {
        "Escape" if visible -> #(
          change(TooltipState(..state, dismissed: True)),
          True,
        )
        _ -> #(change(state), False)
      }
    })
  let children = case visible {
    True -> [
      trigger,
      text(value)
        |> glui.attr("role", "tooltip")
        |> glui.label(value)
        |> glui.style([
          s.absolute(),
          s.left(0),
          s.top(42),
          s.nowrap(),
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
