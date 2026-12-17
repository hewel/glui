import gleam/list
import gleam/option.{Some}
import glui.{type Node}
import glui/headless/collection
import glui/headless/menubar as h_menubar
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Styles {
  Styles(bar: List(Style), trigger: List(Style), trigger_active: List(Style))
}

pub fn styles() -> Styles {
  Styles([], [], [])
}

pub fn bar(
  parts: h_menubar.Parts(msg),
  children: List(Node(msg)),
) -> Node(msg) {
  bar_with(parts, children, styles())
}

pub fn bar_with(
  parts: h_menubar.Parts(msg),
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let node =
    glui.row(children)
    |> glui.style([
      s.items_center(),
      s.start(),
      t.gap(t.Space1),
      t.padding(t.Space1),
      t.bg(t.Background),
      t.border(t.Border),
      t.rounded(t.RadiusMd),
      t.corners(),
      ..styles.bar
    ])
  h_menubar.bar(parts)(node)
}

pub fn trigger(
  parts: h_menubar.Parts(msg),
  item: collection.Item,
) -> Node(msg) {
  trigger_with(parts, item, styles())
}

fn active(styles: Styles) {
  [t.bg(t.Accent), t.text(t.AccentForeground), ..styles.trigger_active]
}

/// Pass the result to trigger_with to retain the highlight while focus is in a child menu.
pub fn trigger_styles(
  state: h_menubar.State,
  item: collection.Item,
  styles: Styles,
) -> Styles {
  case h_menubar.active(state) == Some(item.id) && !item.disabled {
    True ->
      Styles(..styles, trigger: list.append(styles.trigger, active(styles)))
    False -> styles
  }
}

pub fn trigger_with(
  parts: h_menubar.Parts(msg),
  item: collection.Item,
  styles: Styles,
) -> Node(msg) {
  let highlight = active(styles)
  let node =
    glui.row([glui.text(item.label)])
    |> glui.style([
      s.items_center(),
      s.min_h(8),
      t.padding_x(t.Space3),
      t.rounded(t.RadiusXs),
      t.corners(),
      s.text_px(t.text_px(t.TextSm)),
      s.weight(t.weight_value(t.Medium)),
      t.text(t.Foreground),
      s.hover(highlight),
      s.focus(highlight),
      s.active(highlight),
      t.focus_visible(),
      control.feedback(),
      control.disabled(),
      ..styles.trigger
    ])
  h_menubar.trigger(parts, item)(node)
}
