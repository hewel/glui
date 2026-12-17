import gleam/option.{None, Some}
import glui.{type Node}
import glui/headless/collection
import glui/headless/select as h_select
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/dropdown_menu
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    root: List(Style),
    trigger: List(Style),
    content: List(Style),
    item: List(Style),
    item_highlighted: List(Style),
    indicator: List(Style),
    label: List(Style),
    placeholder: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [], [], [], [])
}

pub fn trigger(parts: h_select.Parts(msg), placeholder: String) -> Node(msg) {
  trigger_with(parts, placeholder, styles())
}

pub fn trigger_with(
  parts: h_select.Parts(msg),
  placeholder: String,
  styles: Styles,
) -> Node(msg) {
  let value = case h_select.selected_item(parts) {
    Some(item) -> dropdown_menu.item_label(item.label, styles.label)
    None ->
      dropdown_menu.item_label(placeholder, [
        t.text(t.MutedForeground),
        ..styles.placeholder
      ])
  }
  trigger_content(parts, [value], styles)
}

pub fn trigger_content(
  parts: h_select.Parts(msg),
  content: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let value =
    glui.row(content)
    |> glui.style([
      s.items_center(),
      s.start(),
      s.min_w(0),
      t.gap(t.Space2),
      s.grow(),
    ])
  let chevron_angle = case h_select.is_open(parts) {
    True -> 180
    False -> 0
  }
  let arrow =
    dropdown_menu.icon("chevron_down", [
      t.text(t.MutedForeground),
      s.rotate(chevron_angle),
      s.transition(m.Rotate, over: t.toggle),
    ])
  let node =
    glui.row([value, arrow])
    |> glui.style([
      s.w_percent(100),
      s.min_w(0),
      s.start(),
      s.items_center(),
      t.gap(t.Space2),
      s.min_h(10),
      t.padding_x(t.Space3),
      t.padding_y(t.Space1),
      t.rounded(t.RadiusMd),
      t.corners(),
      t.border(t.Input),
      t.bg(t.Background),
      t.text(t.Foreground),
      s.text_px(t.text_px(t.TextSm)),
      s.hover([t.border(t.BorderStrong)]),
      t.focus_visible(),
      control.disabled(),
      control.feedback(),
      ..styles.trigger
    ])
  h_select.trigger(parts)(node)
}

pub fn content(
  parts: h_select.Parts(msg),
  children: List(Node(msg)),
) -> Node(msg) {
  content_with(parts, children, styles())
}

pub fn content_with(
  parts: h_select.Parts(msg),
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  case h_select.mounted(parts) {
    False -> glui.column([])
    True ->
      h_select.content(parts)(
        dropdown_menu.panel(children, [
          s.max_h(80),
          s.scroll(),
          ..styles.content
        ]),
      )
  }
}

pub fn item(parts: h_select.Parts(msg), item: collection.Item) -> Node(msg) {
  item_content(
    parts,
    item,
    [dropdown_menu.item_label(item.label, [])],
    styles(),
  )
}

pub fn item_content(
  parts: h_select.Parts(msg),
  item: collection.Item,
  content: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let row =
    h_select.Row(
      item,
      h_select.selected(parts) == Some(item.id),
      h_select.highlighted(parts) == Some(item.id),
      h_select.item(parts, item),
    )
  row_item_content(row, content, styles)
}

pub fn row_item(row: h_select.Row(msg), styles: Styles) -> Node(msg) {
  row_item_content(
    row,
    [dropdown_menu.item_label(row.item.label, styles.label)],
    styles,
  )
}

pub fn row_item_content(
  row: h_select.Row(msg),
  content: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let body =
    glui.row(content)
    |> glui.style([
      s.items_center(),
      s.start(),
      s.min_w(0),
      t.gap(t.Space2),
      s.grow(),
    ])
  let children = case row.selected {
    True -> [body, dropdown_menu.icon("check_small", styles.indicator)]
    False -> [body]
  }
  let highlight = case row.highlighted {
    True -> [
      t.bg(t.Accent),
      t.text(t.AccentForeground),
      ..styles.item_highlighted
    ]
    False -> []
  }
  row.decorator(dropdown_menu.item_surface(
    children,
    t.PopoverForeground,
    styles.item,
    highlight,
  ))
}

pub fn group_label(text: String) -> Node(msg) {
  dropdown_menu.label(text)
}

pub fn separator() -> Node(msg) {
  dropdown_menu.separator()
}

pub fn select(parts: h_select.Parts(msg), placeholder: String) -> Node(msg) {
  select_with(parts, placeholder, styles())
}

pub fn select_with(
  parts: h_select.Parts(msg),
  placeholder: String,
  styles: Styles,
) -> Node(msg) {
  let opener = trigger_with(parts, placeholder, styles)
  let children = case h_select.mounted(parts) {
    False -> [opener]
    True -> {
      let options =
        glui.keyed_list_by(
          h_select.rows(parts),
          fn(row) { row.item.id },
          row_item(_, styles),
        )
        |> glui.style([
          s.stretch(),
          s.start(),
          s.w_percent(100),
          t.gap(t.Space1),
        ])
      [opener, content_with(parts, [options], styles)]
    }
  }
  glui.column(children)
  |> glui.style([s.stretch(), s.start(), s.w_percent(100), ..styles.root])
}
