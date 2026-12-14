import gleam/float
import gleam/int
import gleam/string
import lusx
import lusx/style as s
import ui
import ui/components/primitives.{control, focus_ring, row, stack}

/// The pointer surface has a fixed logical width so local pointer coordinates
/// and keyboard changes share the same clamped value range.
pub fn slider(
  id: String,
  title: String,
  min: Int,
  max: Int,
  value: Int,
  width: Int,
  disabled: Bool,
  change: fn(Int) -> msg,
) -> ui.Node(msg) {
  let width = int.max(width, 44)
  let max = int.max(min, max)
  let value = int.clamp(value, min, max)
  let diameter = 16
  let travel = width - diameter
  let stop = travel * { value - min } / int.max(1, max - min)
  let from_pointer = fn(data) {
    let x = case string.split(data, ",") {
      [x, ..] ->
        case float.parse(x) {
          Ok(x) -> float.round(x)
          Error(_) ->
            case int.parse(x) {
              Ok(x) -> x
              Error(_) -> stop + diameter / 2
            }
        }
      [] -> stop + diameter / 2
    }
    let step = int.clamp(x - diameter / 2, 0, travel)
    change(min + { step * { max - min } + travel / 2 } / travel)
  }
  stack([
    row([])
      |> lusx.inline([
        s.absolute(),
        s.inset(18, 0, 18, 0),
        s.rounded_px(3),
        s.bg_token("disabled"),
      ]),
    row([])
      |> lusx.inline([
        s.absolute(),
        s.inset(18, width - stop - diameter / 2, 18, 0),
        s.rounded_px(3),
        s.bg_token("accent"),
      ]),
    row([])
      |> lusx.inline([
        s.absolute(),
        s.inset(12, width - stop - diameter, 12, stop),
        s.rounded_px(8),
        s.bg_token("panel"),
        s.border_px_token(2, "accent"),
        s.shadow_xs(),
      ]),
  ])
  |> control(id, "slider", title, disabled || min == max)
  |> ui.attr("a11y_value", int.to_string(value))
  |> ui.attr("a11y_min", int.to_string(min))
  |> ui.attr("a11y_max", int.to_string(max))
  |> ui.on("set_value", fn(raw) {
    let next = case int.parse(raw) {
      Ok(next) -> int.clamp(next, min, max)
      Error(_) -> value
    }
    change(next)
  })
  |> ui.on("click", from_pointer)
  |> ui.on("drag", from_pointer)
  |> ui.listen("key_down", False, fn(key) {
    let #(next, handled) = case key {
      "ArrowLeft" | "ArrowDown" -> #(value - 1, True)
      "ArrowRight" | "ArrowUp" -> #(value + 1, True)
      "PageDown" -> #(value - int.max(1, { max - min } / 10), True)
      "PageUp" -> #(value + int.max(1, { max - min } / 10), True)
      "Home" -> #(min, True)
      "End" -> #(max, True)
      _ -> #(value, False)
    }
    #(change(int.clamp(next, min, max)), handled)
  })
  |> lusx.inline([
    s.w_px(width),
    s.h(10),
    s.rounded_px(8),
    focus_ring(),
  ])
}
