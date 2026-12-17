import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/result
import glui.{type Node}
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Mode {
  Text
  Password
  Number
}

/// Number steps are integers. Missing or nonpositive steps default to one.
/// Without a submit message, Enter sends the current value through on_change.
pub type Config(msg) {
  Config(
    id: String,
    label: String,
    value: String,
    placeholder: String,
    size: t.Size,
    disabled: Bool,
    invalid: Bool,
    mode: Mode,
    on_change: fn(String) -> msg,
    on_submit: Option(msg),
    min: Option(Int),
    max: Option(Int),
    step: Option(Int),
  )
}

pub fn config(
  id: String,
  label: String,
  value: String,
  on_change: fn(String) -> msg,
) -> Config(msg) {
  Config(
    id,
    label,
    value,
    "",
    t.Md,
    False,
    False,
    Text,
    on_change,
    None,
    None,
    None,
    None,
  )
}

/// Root and input target the same native editor. Action styles apply while active.
pub type Styles {
  Styles(root: List(Style), input: List(Style), action: List(Style))
}

pub fn styles() -> Styles {
  Styles([], [], [])
}

pub fn input(
  id: String,
  label: String,
  value: String,
  on_change: fn(String) -> msg,
) -> Node(msg) {
  input_with(config(id, label, value, on_change), styles())
}

pub fn password(
  id: String,
  label: String,
  value: String,
  on_change: fn(String) -> msg,
) -> Node(msg) {
  input_with(
    Config(..config(id, label, value, on_change), mode: Password),
    styles(),
  )
}

pub fn number(
  id: String,
  label: String,
  value: String,
  on_change: fn(String) -> msg,
) -> Node(msg) {
  input_with(
    Config(..config(id, label, value, on_change), mode: Number),
    styles(),
  )
}

pub fn input_with(c: Config(msg), styles: Styles) -> Node(msg) {
  let mode = case c.mode {
    Text -> ""
    Password -> "password"
    Number -> "number"
  }
  let overrides = list.append(styles.root, styles.input)
  let overrides = case styles.action {
    [] -> overrides
    action -> list.append(overrides, [s.active(action)])
  }
  let node = editor(c, mode, control.sizing(c.size), overrides)
  case c.mode {
    Number -> spinbutton(node, c)
    _ -> node
  }
}

@internal
pub fn editor(
  c: Config(msg),
  mode: String,
  dimensions: List(Style),
  overrides: List(Style),
) -> Node(msg) {
  let submit = case c.on_submit {
    Some(message) -> message
    None -> c.on_change(c.value)
  }
  glui.input(
    c.value,
    placeholder: c.placeholder,
    on_change: c.on_change,
    submit: submit,
  )
  |> glui.id(c.id)
  |> glui.role(case c.mode {
    Number -> "spinbutton"
    _ -> "textbox"
  })
  |> glui.label(c.label)
  |> glui.attr("mode", mode)
  |> glui.disabled(c.disabled)
  |> glui.invalid(c.invalid)
  |> glui.style(control.compose(
    [
      s.w_percent(100),
      s.align_left(),
      s.text_px(t.text_px(t.TextSm)),
      t.text(t.Foreground),
      t.bg(t.Background),
      t.rounded(t.RadiusMd),
      t.corners(),
      t.border(t.Input),
    ],
    [],
    dimensions,
    [
      s.hover([t.border(t.BorderStrong)]),
      t.focus_visible(),
      control.disabled(),
      control.feedback(),
      s.invalid([t.border(t.Destructive)]),
    ],
    overrides,
  ))
}

fn spinbutton(node: Node(msg), c: Config(msg)) -> Node(msg) {
  let min = c.min
  let max = case min, c.max {
    Some(low), Some(high) if high < low -> min
    _, high -> high
  }
  let node = case min {
    Some(low) -> glui.attr(node, "a11y_min", int.to_string(low))
    None -> node
  }
  let node = case max {
    Some(high) -> glui.attr(node, "a11y_max", int.to_string(high))
    None -> node
  }
  let value = c.value
  let parsed = int.parse(value)
  let node = case parsed {
    Ok(n) -> glui.attr(node, "a11y_value", int.to_string(n))
    Error(_) -> node
  }
  case c.disabled {
    True -> node
    False -> {
      let change = c.on_change
      let current = result.unwrap(parsed, 0)
      let step = int.max(1, option.unwrap(c.step, 1))
      glui.listen(node, "key_down", False, fn(key) {
        case key {
          "ArrowUp" -> #(change(bounded(current + step, min, max)), True)
          "ArrowDown" -> #(change(bounded(current - step, min, max)), True)
          _ -> #(change(value), False)
        }
      })
    }
  }
}

fn bounded(value: Int, min: Option(Int), max: Option(Int)) -> String {
  let value = int.max(value, option.unwrap(min, value))
  int.to_string(int.min(value, option.unwrap(max, value)))
}
