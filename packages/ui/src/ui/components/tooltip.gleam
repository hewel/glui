import lusx
import lusx/style as s
import ui
import ui/components/primitives.{stack, text}

pub opaque type TooltipState {
  TooltipState(hovered: Bool, focused: Bool, dismissed: Bool)
}

pub fn tooltip_state() -> TooltipState {
  TooltipState(False, False, False)
}

pub fn tooltip(
  trigger: ui.Node(msg),
  value: String,
  state: TooltipState,
  change: fn(TooltipState) -> msg,
) -> ui.Node(msg) {
  let visible = !state.dismissed && { state.hovered || state.focused }
  let trigger =
    trigger
    |> ui.on("pointer_enter", fn(_) {
      change(TooltipState(..state, hovered: True, dismissed: False))
    })
    |> ui.on("pointer_leave", fn(_) {
      change(TooltipState(..state, hovered: False))
    })
    |> ui.on("focus", fn(_) {
      change(TooltipState(..state, focused: True, dismissed: False))
    })
    |> ui.on("blur", fn(_) { change(TooltipState(..state, focused: False)) })
    |> ui.listen("key_down", False, fn(key) {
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
        |> ui.attr("role", "tooltip")
        |> ui.label(value)
        |> lusx.inline([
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
  stack(children) |> lusx.inline([s.overflow_visible(), s.items_start()])
}
