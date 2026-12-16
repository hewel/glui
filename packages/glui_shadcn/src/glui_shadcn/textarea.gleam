import gleam/int
import gleam/option.{type Option, None}
import glui.{type Node}
import glui/style.{type Style} as s
import glui_shadcn/input
import glui_shadcn/tokens as t

pub type Styles {
  Styles(root: List(Style))
}

pub fn styles() -> Styles {
  Styles([])
}

pub type Config(msg) {
  Config(
    id: String,
    label: String,
    value: String,
    placeholder: String,
    rows: Int,
    min_height: Int,
    disabled: Bool,
    invalid: Bool,
    on_change: fn(String) -> msg,
    on_submit: Option(msg),
  )
}

pub fn config(
  id: String,
  label: String,
  value: String,
  on_change: fn(String) -> msg,
) -> Config(msg) {
  Config(id, label, value, "", 3, 64, False, False, on_change, None)
}

pub fn textarea(
  id: String,
  label: String,
  value: String,
  on_change: fn(String) -> msg,
) -> Node(msg) {
  textarea_with(config(id, label, value, on_change), styles())
}

pub fn textarea_with(c: Config(msg), styles: Styles) -> Node(msg) {
  let editor =
    input.Config(
      ..input.config(c.id, c.label, c.value, c.on_change),
      placeholder: c.placeholder,
      disabled: c.disabled,
      invalid: c.invalid,
      on_submit: c.on_submit,
    )
  let line = t.line_height_percent(t.Normal)
  let height =
    int.max(1, c.rows)
    * t.text_px(t.TextSm)
    * line
    / 100
    + 2
    * t.space_px(t.Space2)
  input.editor(
    editor,
    "multiline",
    [
      s.text_wrap(),
      s.line_height(line),
      t.padding_x(t.Space3),
      t.padding_y(t.Space2),
      s.h_px(int.max(height, c.min_height)),
      s.Property("min_height", int.max(0, c.min_height), 0, 0, 0),
    ],
    styles.root,
  )
}
