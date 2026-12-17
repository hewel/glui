import gleam/list
import gleam/option.{type Option, None, Some}
import glui.{type Node}
import glui/headless/collection
import glui/headless/menu as h_menu
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/separator as divider
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    content: List(Style),
    item: List(Style),
    item_highlighted: List(Style),
    indicator: List(Style),
    shortcut: List(Style),
    label: List(Style),
    separator: List(Style),
  )
}

pub type Tone {
  Default
  Destructive
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [], [], [])
}

pub fn trigger(parts: h_menu.Parts(msg), node: Node(msg)) -> Node(msg) {
  h_menu.trigger(parts)(node)
}

@internal
pub fn panel(children: List(Node(msg)), overrides: List(Style)) -> Node(msg) {
  glui.column(children)
  |> glui.style([
    s.stretch(),
    s.start(),
    t.padding(t.Space1),
    t.bg(t.Popover),
    t.text(t.PopoverForeground),
    t.border(t.Border),
    t.rounded(t.RadiusMd),
    t.corners(),
    s.transform_origin(s.AnchorOrigin),
    s.enter_from([m.opacity(0), m.scale(96), m.translate(0, -4)], over: t.enter),
    s.exit_to([m.opacity(0), m.scale(98)], over: t.exit),
    ..list.append(t.elevation(t.ElevationMd), overrides)
  ])
}

pub fn content(
  parts: h_menu.Parts(msg),
  children: List(Node(msg)),
) -> Node(msg) {
  content_with(parts, children, styles())
}

pub fn content_with(
  parts: h_menu.Parts(msg),
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  case h_menu.mounted(parts) {
    False -> glui.column([])
    True ->
      h_menu.content(parts)(panel(children, [s.min_w(48), ..styles.content]))
  }
}

pub fn sub_content(
  sub_parts: h_menu.Parts(msg),
  children: List(Node(msg)),
) -> Node(msg) {
  content(sub_parts, children)
}

pub fn item(
  parts: h_menu.Parts(msg),
  item: collection.Item,
  shortcut: Option(String),
) -> Node(msg) {
  item_with(parts, item, shortcut, Default, styles())
}

pub fn item_with(
  parts: h_menu.Parts(msg),
  item: collection.Item,
  shortcut: Option(String),
  tone: Tone,
  styles: Styles,
) -> Node(msg) {
  item_content(
    parts,
    item,
    [item_label(item.label, [])],
    shortcut,
    tone,
    styles,
  )
}

pub fn item_content(
  parts: h_menu.Parts(msg),
  item: collection.Item,
  content: List(Node(msg)),
  shortcut: Option(String),
  tone: Tone,
  styles: Styles,
) -> Node(msg) {
  let row =
    h_menu.Row(
      item,
      h_menu.ActionItem,
      h_menu.highlighted(parts) == Some(item.id),
      h_menu.item(parts, item),
    )
  render(row, content, shortcut, tone, styles)
}

pub fn checkbox_item(
  parts: h_menu.Parts(msg),
  item: collection.Item,
  checked: glui.CheckState,
  shortcut: Option(String),
) -> Node(msg) {
  let row =
    h_menu.Row(
      item,
      h_menu.CheckboxItem(checked),
      h_menu.highlighted(parts) == Some(item.id),
      h_menu.checkbox_item(parts, item, checked),
    )
  render(row, [item_label(item.label, [])], shortcut, Default, styles())
}

pub fn radio_item(
  parts: h_menu.Parts(msg),
  item: collection.Item,
  checked: Bool,
  shortcut: Option(String),
) -> Node(msg) {
  let row =
    h_menu.Row(
      item,
      h_menu.RadioItem(checked),
      h_menu.highlighted(parts) == Some(item.id),
      h_menu.radio_item(parts, item, checked),
    )
  render(row, [item_label(item.label, [])], shortcut, Default, styles())
}

pub fn sub_trigger(
  parts: h_menu.Parts(msg),
  item: collection.Item,
  submenu_id: String,
) -> Node(msg) {
  let row =
    h_menu.Row(
      item,
      h_menu.SubTriggerItem(submenu_id),
      h_menu.highlighted(parts) == Some(item.id),
      h_menu.sub_trigger(parts, item, submenu_id),
    )
  render(row, [item_label(item.label, [])], None, Default, styles())
}

@internal
pub fn icon(name: String, overrides: List(Style)) -> Node(msg) {
  let size = t.icon_size(t.Sm)
  glui.column([])
  |> glui.attr("image", "icon:" <> name)
  |> glui.style([s.w_px(size), s.h_px(size), ..overrides])
}

fn indicator(kind: h_menu.ItemKind, styles: Styles) -> Node(msg) {
  let marks = case kind {
    h_menu.CheckboxItem(glui.Checked) -> [icon("check_small", styles.indicator)]
    h_menu.CheckboxItem(glui.Mixed) -> [
      glui.style(glui.row([]), [
        s.w_px(10),
        s.h_px(2),
        t.bg(t.Foreground),
        ..styles.indicator
      ]),
    ]
    h_menu.RadioItem(True) -> [
      glui.style(glui.row([]), [
        s.w_px(8),
        s.h_px(8),
        t.rounded(t.RadiusFull),
        t.bg(t.Foreground),
        ..styles.indicator
      ]),
    ]
    _ -> []
  }
  glui.row(marks)
  |> glui.style([s.w_px(t.icon_size(t.Sm)), s.items_center(), s.center()])
}

fn render(
  row: h_menu.Row(msg),
  content: List(Node(msg)),
  shortcut: Option(String),
  tone: Tone,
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
  let tail = case row.kind, shortcut {
    h_menu.SubTriggerItem(_), _ -> [icon("chevron_right", styles.indicator)]
    _, Some(text) -> [shortcut_hint_with(text, styles)]
    _, None -> []
  }
  let children = case row.kind {
    h_menu.CheckboxItem(_) | h_menu.RadioItem(_) -> [
      indicator(row.kind, styles),
      body,
      ..tail
    ]
    _ -> [body, ..tail]
  }
  let #(ink, surface) = case tone {
    Default -> #(t.PopoverForeground, t.Accent)
    Destructive -> #(t.Destructive, t.DestructiveSurface)
  }
  let highlight = case row.highlighted {
    True -> [t.bg(surface), ..styles.item_highlighted]
    False -> []
  }
  row.decorator(item_surface(children, ink, styles.item, highlight))
}

@internal
pub fn item_label(text: String, overrides: List(Style)) -> Node(msg) {
  glui.text(text)
  |> glui.style([s.align_left(), s.min_w(0), s.truncate(), ..overrides])
}

@internal
pub fn item_surface(
  children: List(Node(msg)),
  ink: t.ColorRole,
  overrides: List(Style),
  highlight: List(Style),
) -> Node(msg) {
  glui.row(children)
  |> glui.style([
    s.w_percent(100),
    s.min_w(0),
    s.start(),
    s.items_center(),
    t.gap(t.Space2),
    t.padding_x(t.Space2),
    t.padding_y(t.Space1),
    s.min_h(8),
    t.rounded(t.RadiusXs),
    t.corners(),
    s.text_px(t.text_px(t.TextSm)),
    t.text(ink),
    s.transitions([m.Background, m.TextColor], over: t.feedback),
    s.disabled([t.text(t.DisabledInk), s.opacity(50)]),
    ..list.append(overrides, highlight)
  ])
}

pub fn label(text: String) -> Node(msg) {
  label_with(text, styles())
}

pub fn label_with(text: String, styles: Styles) -> Node(msg) {
  glui.text(text)
  |> glui.style([
    s.align_left(),
    t.padding_x(t.Space2),
    t.padding_y(t.Space1),
    s.text_px(t.text_px(t.TextSm)),
    s.weight(t.weight_value(t.Semibold)),
    ..styles.label
  ])
}

pub fn separator() -> Node(msg) {
  separator_with(styles())
}

pub fn separator_with(styles: Styles) -> Node(msg) {
  divider.separator_with(
    divider.Horizontal,
    False,
    divider.Styles(styles.separator),
  )
}

pub fn shortcut_hint(text: String) -> Node(msg) {
  shortcut_hint_with(text, styles())
}

fn shortcut_hint_with(text: String, styles: Styles) -> Node(msg) {
  glui.text(text)
  |> glui.style([
    t.text(t.MutedForeground),
    s.text_px(t.text_px(t.TextXs)),
    ..styles.shortcut
  ])
}

pub fn entries(parts: h_menu.Parts(msg)) -> List(Node(msg)) {
  entries_with(parts, styles())
}

pub fn entries_with(
  parts: h_menu.Parts(msg),
  styles: Styles,
) -> List(Node(msg)) {
  list.map(h_menu.rows(parts), fn(row) {
    render(row, [item_label(row.item.label, [])], None, Default, styles)
  })
}

pub fn menu(
  parts: h_menu.Parts(msg),
  trigger_node: Node(msg),
  children: List(Node(msg)),
) -> Node(msg) {
  let opener = trigger(parts, trigger_node)
  case h_menu.mounted(parts) {
    False -> glui.column([opener])
    True -> glui.column([opener, content(parts, children)])
  }
  |> glui.style([s.items_start(), s.start()])
}
