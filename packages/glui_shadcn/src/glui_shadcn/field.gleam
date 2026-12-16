import gleam/option.{type Option, None, Some}
import glui.{type Node}
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/label as caption
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    root: List(Style),
    label: List(Style),
    description: List(Style),
    error: List(Style),
    group: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [])
}

pub fn field(
  id: String,
  label: String,
  description: Option(String),
  error: Option(String),
  required: Bool,
  control: Node(msg),
) -> Node(msg) {
  field_with(id, label, description, error, required, control, styles())
}

pub fn field_with(
  id: String,
  label: String,
  description: Option(String),
  error: Option(String),
  required: Bool,
  control: Node(msg),
  styles: Styles,
) -> Node(msg) {
  let control = glui.labelled_by(control, [id <> "-label"])
  let #(control, ids, messages) = case error {
    None -> #(control, [], [])
    Some(text) -> #(glui.invalid(control, True), [id <> "-error"], [
      error_with(id, text, styles),
    ])
  }
  let #(ids, messages) = case description {
    None -> #(ids, messages)
    Some(text) -> #([id <> "-description", ..ids], [
      description_with(id, text, styles),
      ..messages
    ])
  }
  let control = case ids {
    [] -> control
    _ -> glui.described_by(control, ids)
  }
  root_with(
    [label_with(id, label, required, styles), control, ..messages],
    styles,
  )
}

pub fn root(children: List(Node(msg))) -> Node(msg) {
  root_with(children, styles())
}

pub fn root_with(children: List(Node(msg)), styles: Styles) -> Node(msg) {
  glui.column(children)
  |> glui.role("group")
  |> glui.style([
    s.stretch(),
    s.start(),
    s.w_percent(100),
    t.gap(t.Space2),
    ..styles.root
  ])
}

pub fn group(children: List(Node(msg))) -> Node(msg) {
  group_with(children, styles())
}

pub fn group_with(children: List(Node(msg)), styles: Styles) -> Node(msg) {
  glui.column(children)
  |> glui.role("group")
  |> glui.style([
    s.stretch(),
    s.start(),
    s.w_percent(100),
    t.gap(t.Space6),
    ..styles.group
  ])
}

pub fn label(id: String, text: String, required: Bool) -> Node(msg) {
  label_with(id, text, required, styles())
}

pub fn label_with(
  id: String,
  text: String,
  required: Bool,
  styles: Styles,
) -> Node(msg) {
  caption.label_with(
    id <> "-label",
    text,
    required,
    False,
    caption.Styles(styles.label),
  )
}

pub fn description(id: String, text: String) -> Node(msg) {
  description_with(id, text, styles())
}

pub fn description_with(id: String, text: String, styles: Styles) -> Node(msg) {
  glui.text(text)
  |> glui.id(id <> "-description")
  |> glui.style(message(t.MutedForeground, styles.description))
}

pub fn error(id: String, text: String) -> Node(msg) {
  error_with(id, text, styles())
}

pub fn error_with(id: String, text: String, styles: Styles) -> Node(msg) {
  glui.text(text)
  |> glui.id(id <> "-error")
  |> glui.role("alert")
  |> glui.a11y_live("assertive")
  |> glui.style(message(t.Destructive, styles.error))
}

fn message(color: t.ColorRole, overrides: List(Style)) -> List(Style) {
  control.compose(
    [
      s.align_left(),
      s.text_wrap(),
      ..t.typography(t.TextSm, t.Normal, t.Regular)
    ],
    [t.text(color)],
    [],
    [],
    overrides,
  )
}
