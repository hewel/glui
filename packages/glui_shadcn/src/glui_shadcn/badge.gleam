import gleam/list
import glui.{type Node}
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Variant {
  Default
  Secondary
  Destructive
  Outline
  Success
  Warning
}

pub type Styles {
  Styles(root: List(Style), label: List(Style))
}

pub fn styles() -> Styles {
  Styles(root: [], label: [])
}

pub fn badge(label: String) -> Node(msg) {
  badge_with(Default, label, styles())
}

pub fn badge_with(
  variant: Variant,
  label: String,
  styles: Styles,
) -> Node(msg) {
  badge_content(variant, [glui.text(label)], styles)
}

/// Label overrides apply to plain text children, not accompanying icons.
pub fn badge_content(
  variant: Variant,
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let colors = case variant {
    Default -> [t.bg(t.Primary), t.text(t.PrimaryForeground)]
    Secondary -> [t.bg(t.Secondary), t.text(t.SecondaryForeground)]
    Destructive -> [t.bg(t.DestructiveSurface), t.text(t.Destructive)]
    Outline -> [t.inner_border(t.Border), t.text(t.Foreground)]
    Success -> [t.bg(t.SuccessSurface), t.text(t.SuccessInk)]
    Warning -> [t.bg(t.WarningSurface), t.text(t.WarningInk)]
  }
  let children = case styles.label {
    [] -> children
    label ->
      list.map(children, fn(child) {
        case child {
          glui.Text(_) -> glui.style(child, label)
          _ -> child
        }
      })
  }
  let base = [
    s.items_center(),
    s.center(),
    t.gap(t.Space1),
    t.rounded(t.RadiusFull),
    ..t.typography(t.TextXs, t.Normal, t.Medium)
  ]
  glui.row(children)
  |> glui.style(control.compose(
    base,
    colors,
    [t.padding_x(t.Space2), s.h_px(22)],
    [],
    styles.root,
  ))
}
