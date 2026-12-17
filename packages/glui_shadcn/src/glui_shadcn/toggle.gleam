import gleam/list
import glui.{type Node}
import glui/headless/toggle as headless
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Variant {
  Default
  Outline
}

pub type Styles {
  Styles(root: List(Style), label: List(Style))
}

pub fn styles() -> Styles {
  Styles(root: [], label: [])
}

pub fn toggle(
  id: String,
  label: String,
  pressed: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
) -> Node(msg) {
  toggle_with(
    id,
    Default,
    t.Md,
    pressed,
    disabled,
    on_change,
    [glui.text(label)],
    styles(),
  )
}

pub fn toggle_with(
  id: String,
  variant: Variant,
  size: t.Size,
  pressed: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
  content: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let content = case styles.label {
    [] -> content
    label ->
      list.map(content, fn(child) {
        case child {
          glui.Text(_) -> glui.style(child, label)
          _ -> child
        }
      })
  }
  let border = case variant {
    Default -> []
    Outline -> [t.inner_border(t.Input)]
  }
  let surface = case pressed {
    True -> [t.bg(t.Accent), t.text(t.AccentForeground), ..border]
    False -> [t.text(t.Foreground), ..border]
  }
  let root =
    control.compose(
      [
        s.text_px(t.text_px(t.TextSm)),
        s.weight(t.weight_value(t.Medium)),
        ..control.chrome()
      ],
      surface,
      control.sizing(size),
      [
        s.hover([t.bg(t.Muted)]),
        s.active([t.bg(t.ControlPressed)]),
        ..list.append(control.interactions(), control.press())
      ],
      styles.root,
    )
  headless.root(id, pressed, disabled, on_change)(glui.style(
    glui.row(content),
    root,
  ))
}
