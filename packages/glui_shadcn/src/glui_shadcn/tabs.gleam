import gleam/list
import gleam/option.{type Option, None, Some}
import glui.{type Node}
import glui/headless/collection
import glui/headless/tabs as headless
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    root: List(Style),
    list: List(Style),
    trigger: List(Style),
    trigger_active: List(Style),
    panel: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [])
}

/// Keep the visual axis alongside the opaque headless connection.
pub type Parts(msg) {
  Parts(
    headless: headless.Parts(msg),
    direction: Style,
    entries: collection.Collection,
  )
}

pub fn connect(
  id: String,
  items: List(collection.Item),
  selected: Option(String),
  orientation: glui.Orientation,
  rtl: Bool,
  loop: Bool,
  on_change: fn(String) -> msg,
) -> Parts(msg) {
  let direction = case orientation, rtl {
    glui.Vertical, _ -> s.flex_column()
    glui.Horizontal, True -> s.row_reverse()
    glui.Horizontal, False -> s.flex_row()
  }
  let config =
    headless.Config(
      id,
      collection.from_items(items),
      selected,
      orientation,
      rtl,
      loop,
      on_change,
    )
  Parts(headless.connect(config), direction, config.items)
}

pub fn list(parts: Parts(msg), children: List(Node(msg))) -> Node(msg) {
  list_with(parts, children, styles())
}

pub fn list_with(
  parts: Parts(msg),
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let strip =
    glui.row(children)
    |> glui.style([
      parts.direction,
      case parts.direction == s.flex_column() {
        True -> s.stretch()
        False -> s.items_center()
      },
      s.start(),
      t.bg(t.Muted),
      t.padding(t.Space1),
      t.rounded(t.RadiusLg),
      t.corners(),
      ..styles.list
    ])
  headless.list(parts.headless)(strip)
}

pub fn trigger(parts: Parts(msg), item: collection.Item) -> Node(msg) {
  trigger_with(parts, item, [glui.text(item.label)], styles())
}

pub fn trigger_with(
  parts: Parts(msg),
  item: collection.Item,
  content: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let #(surface, overrides) = case
    headless.is_selected(parts.headless, item.id)
  {
    True -> #(
      [t.bg(t.Card), t.text(t.CardForeground), s.shadow_sm()],
      list.append(styles.trigger, styles.trigger_active),
    )
    False -> #(
      [t.text(t.MutedForeground), s.hover([t.text(t.Foreground)])],
      styles.trigger,
    )
  }
  let chrome =
    control.compose(
      [
        s.text_px(t.text_px(t.TextSm)),
        s.weight(t.weight_value(t.Medium)),
        ..control.chrome()
      ],
      surface,
      control.sizing(t.Sm),
      control.interactions(),
      overrides,
    )
  headless.trigger(parts.headless, item)(glui.style(glui.row(content), chrome))
}

pub fn panel(
  parts: Parts(msg),
  item_id: String,
  children: List(Node(msg)),
) -> Node(msg) {
  panel_with(parts, item_id, children, styles())
}

pub fn panel_with(
  parts: Parts(msg),
  item_id: String,
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  case headless.is_selected(parts.headless, item_id) {
    False -> glui.column([])
    True -> {
      let body =
        glui.style(glui.column(children), [
          s.stretch(),
          s.start(),
          s.w_percent(100),
          t.focus_visible(),
          t.gap(t.Space2),
          s.enter_from([m.opacity(0)], over: t.feedback),
          ..styles.panel
        ])
      headless.panel(parts.headless, item_id)(body)
    }
  }
}

pub fn tabs(
  id: String,
  items: List(collection.Item),
  selected: Option(String),
  on_change: fn(String) -> msg,
  active_panel: Node(msg),
) -> Node(msg) {
  tabs_with(id, items, selected, on_change, active_panel, styles())
}

pub fn tabs_with(
  id: String,
  items: List(collection.Item),
  selected: Option(String),
  on_change: fn(String) -> msg,
  active_panel: Node(msg),
  styles: Styles,
) -> Node(msg) {
  let parts =
    connect(id, items, selected, glui.Horizontal, False, True, on_change)
  let triggers =
    list.map(collection.items(parts.entries), fn(item) {
      trigger_with(parts, item, [glui.text(item.label)], styles)
    })
  let panels = case selected {
    Some(key) ->
      case collection.get(parts.entries, key) {
        Some(_) -> [panel_with(parts, key, [active_panel], styles)]
        None -> []
      }
    None -> []
  }
  glui.column([list_with(parts, triggers, styles), ..panels])
  |> glui.style([
    s.stretch(),
    s.start(),
    s.w_percent(100),
    t.gap(t.Space2),
    ..styles.root
  ])
}
