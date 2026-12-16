import gleam/int
import gleam/list
import glui.{type Node}
import glui/style.{type Style} as s
import glui/time.{type Time}
import glui_shadcn/button
import glui_shadcn/input
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    root: List(Style),
    controls: List(Style),
    input: List(Style),
    presets: List(Style),
    preset: List(Style),
    preset_active: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [], [])
}

pub fn time_picker(
  id: String,
  label: String,
  value: Time,
  presets: List(Time),
  disabled: Bool,
  on_change: fn(Time) -> msg,
) -> Node(msg) {
  time_picker_with(id, label, value, presets, disabled, on_change, styles())
}

pub fn time_picker_with(
  id: String,
  label: String,
  value: Time,
  presets: List(Time),
  disabled: Bool,
  on_change: fn(Time) -> msg,
  styles: Styles,
) -> Node(msg) {
  let clock = time.clock(value)
  let change = fn(draft) {
    let assert Ok(next) = time.parse_clock(draft)
    on_change(next)
  }
  let controls =
    glui.row([
      field(
        id <> "-hour",
        label <> " hour",
        clock.hour,
        23,
        disabled,
        fn(hour) { change(time.Clock(..clock, hour: hour)) },
        styles.input,
      ),
      glui.text(":") |> glui.style([t.text(t.MutedForeground)]),
      field(
        id <> "-minute",
        label <> " minute",
        clock.minute,
        59,
        disabled,
        fn(minute) { change(time.Clock(..clock, minute: minute)) },
        styles.input,
      ),
    ])
    |> glui.style([
      s.items_center(),
      s.start(),
      t.gap(t.Space2),
      ..styles.controls
    ])
  let children = case presets {
    [] -> [controls]
    _ -> {
      let pills =
        list.index_map(presets, fn(preset, i) {
          let active = preset == value
          let #(variant, paint) = case active {
            True -> #(
              button.Default,
              list.append(styles.preset, styles.preset_active),
            )
            False -> #(button.Outline, styles.preset)
          }
          button.button_with(
            button.Config(
              id <> "-preset-" <> int.to_string(i),
              variant,
              button.DefaultSize(t.Sm),
              disabled,
              on_change(preset),
              [glui.text(time.to_string(preset))],
            ),
            button.Styles(
              [
                t.rounded(t.RadiusFull),
                s.corners_round(),
                s.tabular_nums(),
                ..paint
              ],
              [],
            ),
          )
          |> glui.selected(active)
        })
      [
        controls,
        glui.row(pills)
          |> glui.style([s.start(), s.wrap(), t.gap(t.Space2), ..styles.presets]),
      ]
    }
  }
  glui.column(children)
  |> glui.id(id)
  |> glui.role("group")
  |> glui.label(label)
  |> glui.disabled(disabled)
  |> glui.style([s.items_start(), s.start(), t.gap(t.Space3), ..styles.root])
}

fn field(
  id: String,
  label: String,
  text: String,
  max: Int,
  disabled: Bool,
  change: fn(String) -> msg,
  overrides: List(Style),
) -> Node(msg) {
  let assert Ok(current) = int.parse(text)
  let set = fn(n) { change(int.to_string(int.clamp(n, 0, max))) }
  let edit = fn(raw) {
    case int.parse(raw) {
      Ok(n) -> set(n)
      Error(_) -> change(text)
    }
  }
  let config =
    input.Config(
      ..input.config(id, label, text, edit),
      mode: input.Number,
      disabled: disabled,
    )
  let node =
    input.editor(config, "number", control.sizing(t.Md), [
      s.w_px(t.space_px(t.Space16)),
      s.align_center(),
      s.tabular_nums(),
      ..overrides
    ])
    |> glui.attr("a11y_min", "0")
    |> glui.attr("a11y_max", int.to_string(max))
    |> glui.attr("a11y_value", int.to_string(current))
  case disabled {
    True -> node
    False ->
      glui.listen_keys(node, ["ArrowUp", "ArrowDown", "Home", "End"], fn(key) {
        let n = case key {
          "ArrowUp" -> current + 1
          "ArrowDown" -> current - 1
          "Home" -> 0
          "End" -> max
          _ -> current
        }
        #(set(n), True)
      })
  }
}
