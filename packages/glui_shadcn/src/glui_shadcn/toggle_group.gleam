import gleam/list
import glui.{type Node}
import glui/headless/collection
import glui/headless/toggle_group as headless
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/toggle
import glui_shadcn/tokens as t

pub type Styles {
  Styles(root: List(Style), item: List(Style), label: List(Style))
}

pub fn styles() -> Styles {
  Styles([], [], [])
}

pub fn root(
  parts: headless.Parts(msg),
  label: String,
  children: List(Node(msg)),
  orientation: glui.Orientation,
  rtl: Bool,
  styles: Styles,
) -> Node(msg) {
  let direction = case orientation, rtl {
    glui.Vertical, _ -> s.flex_column()
    glui.Horizontal, True -> s.row_reverse()
    glui.Horizontal, False -> s.flex_row()
  }
  let group =
    glui.row(children)
    |> glui.label(label)
    |> glui.style([
      direction,
      case orientation {
        glui.Vertical -> s.stretch()
        glui.Horizontal -> s.items_center()
      },
      s.start(),
      t.gap(t.Space1),
      ..styles.root
    ])
  headless.root(parts)(group)
}

pub fn item(
  parts: headless.Parts(msg),
  entry: collection.Item,
  variant: toggle.Variant,
  size: t.Size,
  content: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let border = case variant {
    toggle.Default -> []
    toggle.Outline -> [t.inner_border(t.Input)]
  }
  let surface = case headless.is_pressed(parts, entry.id) {
    True -> [t.bg(t.Accent), t.text(t.AccentForeground), ..border]
    False -> [t.text(t.Foreground), ..border]
  }
  let chrome =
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
      styles.item,
    )
  headless.item(parts, entry)(glui.style(glui.row(content), chrome))
}

pub fn toggle_group(
  id: String,
  label: String,
  items: List(collection.Item),
  selection: headless.Selection,
  allow_deselect: Bool,
  variant: toggle.Variant,
  size: t.Size,
  disabled: Bool,
  on_change: fn(headless.Selection) -> msg,
) -> Node(msg) {
  toggle_group_with(
    id,
    label,
    items,
    selection,
    allow_deselect,
    variant,
    size,
    disabled,
    on_change,
    glui.Horizontal,
    False,
    styles(),
  )
}

pub fn toggle_group_with(
  id: String,
  label: String,
  items: List(collection.Item),
  selection: headless.Selection,
  allow_deselect: Bool,
  variant: toggle.Variant,
  size: t.Size,
  disabled: Bool,
  on_change: fn(headless.Selection) -> msg,
  orientation: glui.Orientation,
  rtl: Bool,
  styles: Styles,
) -> Node(msg) {
  let entries = collection.from_items(items)
  let parts =
    headless.connect(headless.Config(
      id,
      entries,
      selection,
      allow_deselect,
      orientation,
      rtl,
      disabled,
      on_change,
    ))
  let children =
    list.map(collection.items(entries), fn(entry) {
      let title = case styles.label {
        [] -> glui.text(entry.label)
        overrides -> glui.style(glui.text(entry.label), overrides)
      }
      item(parts, entry, variant, size, [title], styles)
    })
  root(parts, label, children, orientation, rtl, styles)
}
