import gleam/float
import gleam/int
import gleam/option.{type Option, None, Some}
import gleam/string
import glui
import glui/headless/part

pub type Range {
  Range(min: Int, max: Int, step: Int)
}

pub fn range(min: Int, max: Int, step: Int) -> Range {
  Range(int.min(min, max), int.max(min, max), int.max(1, step))
}

pub type Geometry {
  Geometry(
    track_length: Int,
    thumb_inset: Int,
    orientation: glui.Orientation,
    rtl: Bool,
  )
}

pub fn horizontal(track_length: Int) -> Geometry {
  Geometry(track_length, 0, glui.Horizontal, False)
}

/// Both endpoints are reachable even when the final step is shorter.
pub fn clamp(range: Range, value: Int) -> Int {
  case value >= range.max {
    True -> range.max
    False -> {
      let offset = int.max(0, value - range.min)
      let steps = { offset + range.step / 2 } / range.step
      int.min(range.max, range.min + steps * range.step)
    }
  }
}

pub fn percent(range: Range, value: Int) -> Float {
  case range.max == range.min {
    True -> 0.0
    False ->
      int.to_float(clamp(range, value) - range.min)
      /. int.to_float(range.max - range.min)
  }
}

pub fn step_by(range: Range, value: Int, delta_steps: Int) -> Int {
  let value = clamp(range, value)
  // Count a partial final step as one step when moving back from max.
  case delta_steps {
    0 -> value
    _ -> {
      let index = { value - range.min + range.step - 1 } / range.step
      int.clamp(
        range.min + { index + delta_steps } * range.step,
        range.min,
        range.max,
      )
    }
  }
}

fn coordinate(raw: String) -> Result(Float, Nil) {
  case int.parse(raw) {
    Ok(n) -> Ok(int.to_float(n))
    Error(_) -> float.parse(raw)
  }
}

pub fn from_pointer(
  range: Range,
  geometry: Geometry,
  payload: String,
) -> Option(Int) {
  let inset = int.max(0, geometry.thumb_inset)
  let travel = geometry.track_length - 2 * inset
  // Drag samples append delta and origin coordinates after local x,y.
  case string.split(payload, ",") {
    [x, y] | [x, y, _, _, _, _] if travel > 0 ->
      case coordinate(x), coordinate(y) {
        Ok(x), Ok(y) -> {
          let length = int.to_float(geometry.track_length)
          let position = case geometry.orientation, geometry.rtl {
            glui.Horizontal, False -> x
            glui.Horizontal, True -> length -. x
            glui.Vertical, _ -> length -. y
          }
          let ratio =
            float.clamp(
              { position -. int.to_float(inset) } /. int.to_float(travel),
              0.0,
              1.0,
            )
          let offset = ratio *. int.to_float(range.max - range.min)
          let steps = float.round(offset /. int.to_float(range.step))
          case ratio == 1.0 {
            True -> Some(range.max)
            False -> Some(int.min(range.max, range.min + steps * range.step))
          }
        }
        _, _ -> None
      }
    _ -> None
  }
}

pub fn root(
  id: String,
  range: Range,
  value: Int,
  geometry: Geometry,
  disabled: Bool,
  on_change: fn(Int) -> msg,
) -> part.Decorator(msg) {
  let value = clamp(range, value)
  fn(node) {
    let node =
      node
      |> glui.id(id)
      |> glui.role("slider")
      |> glui.orientation(geometry.orientation)
      |> glui.attr("a11y_min", int.to_string(range.min))
      |> glui.attr("a11y_max", int.to_string(range.max))
      |> glui.attr("a11y_value", int.to_string(value))
      |> glui.disabled(disabled)
    case disabled {
      True -> glui.tab_index(node, -1)
      False -> {
        let pointer = fn(payload) {
          on_change(option.unwrap(from_pointer(range, geometry, payload), value))
        }
        // Preventing either start event cancels native focus or drag capture.
        node
        |> glui.tab_index(0)
        |> glui.on("pointer_down", pointer)
        |> glui.on("drag_start", pointer)
        |> glui.listen("drag", False, fn(data) { #(pointer(data), True) })
        |> glui.listen("increment", False, fn(_) {
          #(on_change(step_by(range, value, 1)), True)
        })
        |> glui.listen("decrement", False, fn(_) {
          #(on_change(step_by(range, value, -1)), True)
        })
        |> glui.listen_keys(
          [
            "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "PageUp",
            "PageDown", "Home", "End",
          ],
          fn(key) {
            let next = case key, geometry.rtl {
              "Home", _ -> range.min
              "End", _ -> range.max
              "PageUp", _ -> step_by(range, value, 10)
              "PageDown", _ -> step_by(range, value, -10)
              "ArrowLeft", True | "ArrowRight", False | "ArrowUp", _ ->
                step_by(range, value, 1)
              _, _ -> step_by(range, value, -1)
            }
            #(on_change(next), True)
          },
        )
      }
    }
  }
}
