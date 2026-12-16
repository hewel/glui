import glui.{type Node}
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Variant {
  Default
  Info
  Success
  Warning
  Destructive
}

pub type Styles {
  Styles(root: List(Style), title: List(Style), description: List(Style))
}

pub fn styles() -> Styles {
  Styles([], [], [])
}

pub fn simple(variant: Variant, heading: String, body: String) -> Node(msg) {
  alert(variant, [title(heading), description(body)])
}

pub fn alert(variant: Variant, children: List(Node(msg))) -> Node(msg) {
  alert_with(variant, children, styles())
}

pub fn alert_with(
  variant: Variant,
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let #(role, live) = case variant {
    Warning | Destructive -> #("alert", "assertive")
    Default | Info | Success -> #("status", "polite")
  }
  let #(surface, ink) = case variant {
    Default -> #(t.Card, t.CardForeground)
    Info -> #(t.InfoSurface, t.InfoInk)
    Success -> #(t.SuccessSurface, t.SuccessInk)
    Warning -> #(t.WarningSurface, t.WarningInk)
    Destructive -> #(t.DestructiveSurface, t.Destructive)
  }
  glui.column(children)
  |> glui.role(role)
  |> glui.a11y_live(live)
  |> glui.a11y_atomic(True)
  |> glui.style(control.compose(
    [
      s.stretch(),
      s.start(),
      s.w_percent(100),
      t.border(t.Border),
      t.rounded(t.RadiusLg),
      t.corners(),
      t.padding(t.Space4),
      t.gap(t.Space1),
    ],
    [t.bg(surface), t.text(ink)],
    [],
    [],
    styles.root,
  ))
}

pub fn title(text: String) -> Node(msg) {
  title_with(text, styles())
}

pub fn title_with(text: String, styles: Styles) -> Node(msg) {
  glui.text(text)
  |> glui.style(control.compose(
    [
      s.align_left(),
      s.text_wrap(),
      ..t.typography(t.TextSm, t.Snug, t.Semibold)
    ],
    [],
    [],
    [],
    styles.title,
  ))
}

pub fn description(text: String) -> Node(msg) {
  description_with(text, styles())
}

pub fn description_with(text: String, styles: Styles) -> Node(msg) {
  glui.text(text)
  |> glui.style(control.compose(
    [
      s.align_left(),
      s.text_wrap(),
      ..t.typography(t.TextSm, t.Normal, t.Regular)
    ],
    [],
    [],
    [],
    styles.description,
  ))
}
