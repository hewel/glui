import gleam/float
import gleam/int
import glui/style as s
import glui
import glui/components/primitives.{control}

pub fn input(
  id: String,
  title: String,
  value: String,
  placeholder hint: String,
  disabled disabled: Bool,
  invalid invalid: Bool,
  change change: fn(String) -> msg,
  submit submit: msg,
) -> glui.Node(msg) {
  editor(id, title, "", value, hint, disabled, invalid, change, submit)
}

pub fn textarea(
  id: String,
  title: String,
  value: String,
  placeholder hint: String,
  disabled disabled: Bool,
  invalid invalid: Bool,
  change change: fn(String) -> msg,
  submit submit: msg,
) -> glui.Node(msg) {
  editor(id, title, "multiline", value, hint, disabled, invalid, change, submit)
  |> glui.style([s.h(24), s.text_wrap()])
}

pub fn number_input(
  id: String,
  title: String,
  value: String,
  placeholder hint: String,
  disabled disabled: Bool,
  invalid invalid: Bool,
  change change: fn(String) -> msg,
  submit submit: msg,
) -> glui.Node(msg) {
  editor(id, title, "number", value, hint, disabled, invalid, change, submit)
  |> glui.listen("key_down", False, fn(key) {
    case key {
      "ArrowUp" -> #(change(step_number(value, 1)), True)
      "ArrowDown" -> #(change(step_number(value, -1)), True)
      _ -> #(change(value), False)
    }
  })
}

fn step_number(value: String, step: Int) -> String {
  case int.parse(value) {
    Ok(number) -> int.to_string(number + step)
    Error(_) ->
      case float.parse(value) {
        Ok(number) -> float.to_string(number +. int.to_float(step))
        Error(_) -> int.to_string(step)
      }
  }
}

pub fn password_input(
  id: String,
  title: String,
  value: String,
  placeholder hint: String,
  disabled disabled: Bool,
  invalid invalid: Bool,
  change change: fn(String) -> msg,
  submit submit: msg,
) -> glui.Node(msg) {
  editor(id, title, "password", value, hint, disabled, invalid, change, submit)
}

fn editor(
  id: String,
  title: String,
  mode: String,
  value: String,
  hint: String,
  disabled: Bool,
  invalid: Bool,
  change: fn(String) -> msg,
  submit: msg,
) -> glui.Node(msg) {
  glui.input(value, placeholder: hint, on_change: change, submit: submit)
  |> control(
    id,
    case mode {
      "number" -> "spinbutton"
      _ -> "textbox"
    },
    title,
    disabled,
  )
  |> glui.attr("mode", mode)
  |> glui.invalid(invalid)
  |> glui.style([
    s.w_percent(100),
    s.h_px(38),
    s.px(3),
    s.py(2),
    s.text_px(14),
    s.align_left(),
    s.text_token("text"),
    s.bg_token("panel"),
    s.rounded_px(8),
    s.border_px_token(1, "border_input"),
    s.hover([s.border_token("border_strong")]),
    s.focus_visible([
      s.border_token("focus_ring"),
      s.ring_token(2, 2, "focus_ring"),
    ]),
    s.disabled([s.bg_token("disabled"), s.text_token("disabled_ink")]),
    s.invalid([s.border_token("danger")]),
  ])
}
