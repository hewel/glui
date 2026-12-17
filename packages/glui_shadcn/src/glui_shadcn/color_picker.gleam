import gleam/int
import gleam/list
import gleam/result
import glui.{type Node}
import glui/color.{type Color}
import glui/style.{type Style} as s
import glui_shadcn/input
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    root: List(Style),
    header: List(Style),
    preview: List(Style),
    input: List(Style),
    swatches: List(Style),
    swatch: List(Style),
    swatch_selected: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [], [], [])
}

pub fn color_picker(
  id: String,
  label: String,
  value: Color,
  swatches: List(Color),
  disabled: Bool,
  on_change: fn(Color) -> msg,
) -> Node(msg) {
  color_picker_with(id, label, value, swatches, disabled, on_change, styles())
}

/// Invalid edits retain the controlled color. Use color_picker_text to keep drafts.
pub fn color_picker_with(
  id: String,
  label: String,
  value: Color,
  swatches: List(Color),
  disabled: Bool,
  on_change: fn(Color) -> msg,
  styles: Styles,
) -> Node(msg) {
  color_picker_text(
    id,
    label,
    color.to_string(value),
    value,
    swatches,
    disabled,
    fn(raw) { on_change(result.unwrap(color.parse(raw), value)) },
    on_change,
    styles,
  )
}

/// All editor changes go to on_text; swatches go to on_color. Valid drafts
/// preview immediately and invalid drafts keep the last accepted color.
pub fn color_picker_text(
  id: String,
  label: String,
  text: String,
  value: Color,
  swatches: List(Color),
  disabled: Bool,
  on_text: fn(String) -> msg,
  on_color: fn(Color) -> msg,
  styles: Styles,
) -> Node(msg) {
  let parsed = color.parse(text)
  let current = result.unwrap(parsed, value)
  let side = t.control_height(t.Md)
  let preview =
    glui.column([])
    |> glui.role("img")
    |> glui.label(color.to_string(current))
    |> glui.style([
      s.w_px(side),
      s.h_px(side),
      t.rounded(t.RadiusMd),
      t.corners(),
      t.border(t.Border),
      s.bg(color.rgb(current)),
      ..styles.preview
    ])
  let config =
    input.Config(
      ..input.config(id <> "-hex", label, text, on_text),
      placeholder: "#RRGGBB",
      disabled: disabled,
      invalid: result.is_error(parsed),
    )
  let editor =
    input.input_with(
      config,
      input.Styles([], [s.w_px(128), s.tabular_nums(), ..styles.input], []),
    )
  let header =
    glui.row([preview, editor])
    |> glui.style([
      s.items_center(),
      s.start(),
      t.gap(t.Space2),
      ..styles.header
    ])
  let children = case swatches {
    [] -> [header]
    _ -> {
      let palette =
        list.index_map(swatches, fn(choice, i) {
          let selected = current == choice
          let paint = case selected {
            True ->
              list.append(styles.swatch, [
                t.ring(t.Foreground),
                ..styles.swatch_selected
              ])
            False -> styles.swatch
          }
          let node =
            glui.row([])
            |> glui.id(id <> "-swatch-" <> int.to_string(i))
            |> glui.role("button")
            |> glui.label(color.to_string(choice))
            |> glui.selected(selected)
            |> glui.disabled(disabled)
            |> glui.style([
              s.h_px(t.control_height(t.Sm)),
              t.rounded(t.RadiusSm),
              t.corners(),
              t.border(t.Border),
              s.bg(color.rgb(choice)),
              s.hover([t.border(t.Foreground)]),
              t.focus_visible(),
              control.feedback(),
              s.disabled([s.opacity(50)]),
              ..list.append(control.press(), paint)
            ])
          case disabled {
            True -> glui.tab_index(node, -1)
            False ->
              node
              |> glui.tab_index(0)
              |> glui.on("click", fn(_) { on_color(choice) })
          }
        })
      [
        header,
        glui.column(palette)
          |> glui.style([
            s.grid(6),
            t.gap(t.Space2),
            s.w_px(6 * t.control_height(t.Sm) + 5 * t.space_px(t.Space2)),
            ..styles.swatches
          ]),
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
