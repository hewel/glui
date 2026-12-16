import glui.{type Node}
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Styles {
  Styles(root: List(Style))
}

pub fn styles() -> Styles {
  Styles(root: [])
}

pub fn label(text: String) -> Node(msg) {
  label_with("", text, False, False, styles())
}

pub fn label_with(
  id: String,
  text: String,
  required: Bool,
  disabled: Bool,
  styles: Styles,
) -> Node(msg) {
  let node = case required {
    True -> glui.text(text <> " *") |> glui.label(text <> ", required")
    False -> glui.text(text)
  }
  let node = case id {
    "" -> node
    _ -> glui.id(node, id)
  }
  node
  |> glui.role("label")
  |> glui.disabled(disabled)
  |> glui.style(control.compose(
    [s.align_left(), ..t.typography(t.TextSm, t.Tight, t.Medium)],
    [],
    [],
    [s.disabled([t.text(t.DisabledInk)])],
    styles.root,
  ))
}
