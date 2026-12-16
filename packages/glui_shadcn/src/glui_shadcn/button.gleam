import gleam/list
import glui.{type Node}
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Variant {
  Default
  Secondary
  Destructive
  Outline
  Ghost
  Link
}

pub type ButtonSize {
  DefaultSize(t.Size)
  IconSize(t.Size)
}

pub type Config(msg) {
  Config(
    id: String,
    variant: Variant,
    size: ButtonSize,
    disabled: Bool,
    on_press: msg,
    content: List(Node(msg)),
  )
}

/// The label slot targets plain text children, leaving icons and custom nodes intact.
pub type Styles {
  Styles(root: List(Style), label: List(Style))
}

pub fn styles() -> Styles {
  Styles(root: [], label: [])
}

pub fn motion_styles() -> Styles {
  Styles(
    root: [
      s.transitions(
        [m.Background, m.TextColor, m.InnerBorderColor, m.Opacity],
        over: t.feedback,
      ),
      s.transition(m.Scale, over: m.Spring(180)),
      s.active([s.scale(96)]),
    ],
    label: [],
  )
}

fn appearance(
  variant: Variant,
  size: ButtonSize,
  overrides: List(Style),
) -> List(Style) {
  let colors = case variant {
    Default -> [t.bg(t.Primary), t.text(t.PrimaryForeground)]
    Secondary -> [t.bg(t.Secondary), t.text(t.SecondaryForeground)]
    Destructive -> [t.bg(t.DestructiveSurface), t.text(t.Destructive)]
    Outline -> [
      t.inner_border(t.Input),
      t.bg(t.Background),
      t.text(t.Foreground),
    ]
    Ghost -> [t.text(t.Foreground)]
    Link -> [t.text(t.Primary)]
  }
  let dimensions = case size {
    DefaultSize(scale) -> control.sizing(scale)
    IconSize(scale) -> {
      let side = t.control_height(scale)
      [s.w_px(side), s.h_px(side), s.p(0)]
    }
  }
  let #(hover, active) = case variant {
    Default -> #(t.bg(t.PrimaryHover), t.bg(t.PrimaryPressed))
    Link -> #(t.text(t.PrimaryHover), t.text(t.PrimaryPressed))
    Destructive -> #(t.inner_border(t.Destructive), s.opacity(80))
    Secondary | Outline | Ghost -> #(t.bg(t.Accent), t.bg(t.ControlPressed))
  }
  control.compose(
    [
      s.text_px(t.text_px(t.TextSm)),
      s.weight(t.weight_value(t.Medium)),
      ..control.chrome()
    ],
    colors,
    dimensions,
    [s.hover([hover]), s.active([active]), ..control.interactions()],
    overrides,
  )
}

fn action(label: String, on_press: msg, variant: Variant) -> Node(msg) {
  glui.button(label)
  |> glui.on_click(on_press)
  |> glui.style(appearance(variant, DefaultSize(t.Md), []))
}

pub fn button(label: String, on_press: msg) -> Node(msg) {
  action(label, on_press, Default)
}

pub fn secondary(label: String, on_press: msg) -> Node(msg) {
  action(label, on_press, Secondary)
}

pub fn outline(label: String, on_press: msg) -> Node(msg) {
  action(label, on_press, Outline)
}

pub fn ghost(label: String, on_press: msg) -> Node(msg) {
  action(label, on_press, Ghost)
}

pub fn destructive(label: String, on_press: msg) -> Node(msg) {
  action(label, on_press, Destructive)
}

pub fn icon_button(
  id: String,
  icon_name: String,
  aria_label: String,
  variant: Variant,
  disabled: Bool,
  on_press: msg,
) -> Node(msg) {
  let side = t.icon_size(t.Md)
  let icon =
    glui.column([])
    |> glui.attr("image", "icon:" <> icon_name)
    |> glui.attr("a11y_hidden", "true")
    |> glui.style([s.w_px(side), s.h_px(side)])
  button_with(
    Config(id, variant, IconSize(t.Md), disabled, on_press, [icon]),
    styles(),
  )
  |> glui.label(aria_label)
}

pub fn button_with(config: Config(msg), styles: Styles) -> Node(msg) {
  let content = case styles.label {
    [] -> config.content
    label ->
      list.map(config.content, fn(child) {
        case child {
          glui.Text(_) -> glui.style(child, label)
          _ -> child
        }
      })
  }
  let node =
    glui.row(content) |> glui.role("button") |> glui.disabled(config.disabled)
  let node = case config.id {
    "" -> node
    id -> glui.id(node, id)
  }
  let node = case config.content {
    [glui.Text(text)] -> glui.label(node, text)
    _ -> node
  }
  let node = case config.disabled {
    True -> glui.tab_index(node, -1)
    False -> {
      let message = config.on_press
      node |> glui.tab_index(0) |> glui.on("click", fn(_) { message })
    }
  }
  glui.style(node, appearance(config.variant, config.size, styles.root))
}

// Group radii replace the child's radius, but its shape override must still win.
fn group_end(child: Node(msg), edges: List(Style)) -> Node(msg) {
  case child {
    glui.Styled(node, styles) ->
      glui.style(glui.style(node, [t.corners(), ..styles]), edges)
    _ -> glui.style(child, [t.corners(), ..edges])
  }
}

pub fn button_group(children: List(Node(msg))) -> Node(msg) {
  let joined = case children {
    [] | [_] -> children
    _ -> {
      let radius = t.radius_px(t.RadiusMd)
      let last = list.length(children) - 1
      list.index_map(children, fn(child, index) {
        case index {
          0 -> group_end(child, [s.rounded_left(radius)])
          _ if index == last ->
            group_end(child, [
              s.rounded_right(radius),
              s.border_left(0, 0),
              s.inner_border_left(0, 0),
            ])
          _ ->
            glui.style(child, [
              s.rounded_px(0),
              s.border_left(0, 0),
              s.inner_border_left(0, 0),
            ])
        }
      })
    }
  }
  glui.row(joined)
  |> glui.role("group")
  |> glui.style([s.gap(0), s.items_center(), s.start()])
}
