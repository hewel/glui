import gleam/option.{type Option, None, Some}
import glui.{type Node}
import glui/headless/collection
import glui/headless/command as h_command
import glui/headless/dialog as h_dialog
import glui/headless/part
import glui/style.{type Style} as s
import glui_shadcn/dialog
import glui_shadcn/dropdown_menu
import glui_shadcn/separator as divider
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    root: List(Style),
    input_row: List(Style),
    input: List(Style),
    list: List(Style),
    group: List(Style),
    group_heading: List(Style),
    item: List(Style),
    item_highlighted: List(Style),
    shortcut: List(Style),
    empty: List(Style),
    separator: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [], [], [], [], [], [], [])
}

pub fn root(children: List(Node(msg))) -> Node(msg) {
  root_with(children, styles())
}

pub fn root_with(children: List(Node(msg)), styles: Styles) -> Node(msg) {
  glui.column(children)
  |> glui.style([
    s.stretch(),
    s.start(),
    t.rounded(t.RadiusMd),
    t.corners(),
    t.border(t.Border),
    t.bg(t.Popover),
    t.text(t.PopoverForeground),
    ..styles.root
  ])
}

pub fn input(parts: h_command.Parts(msg), placeholder: String) -> Node(msg) {
  input_with(parts, placeholder, styles())
}

pub fn input_with(
  parts: h_command.Parts(msg),
  placeholder: String,
  styles: Styles,
) -> Node(msg) {
  let search = dropdown_menu.icon("search", [t.text(t.MutedForeground)])
  let editor =
    h_command.input_node(parts, placeholder)
    |> glui.style([
      s.grow(),
      s.min_w(0),
      s.align_left(),
      s.h_px(t.control_height(t.Sm)),
      t.padding(t.Space0),
      s.border_px_token(0, t.color_token(t.Input)),
      t.bg(t.Popover),
      t.text(t.PopoverForeground),
      s.text_px(t.text_px(t.TextSm)),
      t.focus_visible(),
      ..styles.input
    ])
  glui.row([search, editor])
  |> glui.style([
    s.items_center(),
    t.gap(t.Space2),
    t.padding_x(t.Space3),
    s.min_h(11),
    s.border_bottom_token(1, t.color_token(t.Border)),
    ..styles.input_row
  ])
}

pub fn list(
  parts: h_command.Parts(msg),
  children: List(Node(msg)),
) -> Node(msg) {
  list_with(parts, children, styles())
}

pub fn list_with(
  parts: h_command.Parts(msg),
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let body =
    glui.column(children)
    |> glui.style([
      s.stretch(),
      s.start(),
      s.max_h(80),
      s.scroll(),
      t.padding(t.Space1),
      ..styles.list
    ])
  h_command.list(parts)(body)
}

pub fn group(
  id: String,
  heading: String,
  children: List(Node(msg)),
) -> Node(msg) {
  group_with(id, heading, children, styles())
}

pub fn group_with(
  id: String,
  heading: String,
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let heading_id = part.id(id, "heading")
  let label =
    glui.text(heading)
    |> glui.id(heading_id)
    |> glui.style([
      t.padding(t.Space2),
      t.text(t.MutedForeground),
      s.align_left(),
      s.text_px(t.text_px(t.TextXs)),
      ..styles.group_heading
    ])
  let body =
    glui.style(glui.column([label, ..children]), [
      s.stretch(),
      s.start(),
      ..styles.group
    ])
  h_command.group(id, heading_id)(body)
}

pub fn item(
  parts: h_command.Parts(msg),
  item: collection.Item,
  shortcut: Option(String),
) -> Node(msg) {
  let row =
    h_command.Row(
      item,
      h_command.parts_highlighted(parts) == Some(item.id),
      h_command.item(parts, item),
    )
  row_item(row, shortcut, styles())
}

pub fn row_item(
  row: h_command.Row(msg),
  shortcut: Option(String),
  styles: Styles,
) -> Node(msg) {
  let label = dropdown_menu.item_label(row.item.label, [s.grow()])
  let children = case shortcut {
    None -> [label]
    Some(text) -> [label, shortcut_with(text, styles)]
  }
  row_item_content(row, children, styles)
}

pub fn row_item_content(
  row: h_command.Row(msg),
  content: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let highlight = case row.highlighted {
    True -> [
      t.bg(t.Accent),
      t.text(t.AccentForeground),
      ..styles.item_highlighted
    ]
    False -> []
  }
  row.decorator(dropdown_menu.item_surface(
    content,
    t.PopoverForeground,
    styles.item,
    highlight,
  ))
}

pub fn empty(parts: h_command.Parts(msg), message: String) -> Node(msg) {
  empty_with(parts, message, styles())
}

pub fn empty_with(
  parts: h_command.Parts(msg),
  message: String,
  styles: Styles,
) -> Node(msg) {
  let body =
    glui.row([glui.text(message)])
    |> glui.style([
      s.center(),
      t.padding_y(t.Space6),
      t.text(t.MutedForeground),
      s.text_px(t.text_px(t.TextSm)),
      ..styles.empty
    ])
  h_command.empty(parts)(body)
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

pub fn shortcut(text: String) -> Node(msg) {
  shortcut_with(text, styles())
}

pub fn shortcut_with(text: String, styles: Styles) -> Node(msg) {
  glui.style(dropdown_menu.shortcut_hint(text), styles.shortcut)
}

pub fn command(
  parts: h_command.Parts(msg),
  placeholder: String,
  empty_text: String,
) -> Node(msg) {
  command_with(parts, placeholder, empty_text, styles())
}

pub fn command_with(
  parts: h_command.Parts(msg),
  placeholder: String,
  empty_text: String,
  styles: Styles,
) -> Node(msg) {
  let results = case h_command.is_empty(parts) {
    True -> empty_with(parts, empty_text, styles)
    False ->
      glui.keyed_list_by(
        h_command.rows(parts),
        fn(row) { row.item.id },
        row_item(_, None, styles),
      )
      |> glui.style([s.stretch(), s.start(), s.w_percent(100), t.gap(t.Space1)])
  }
  root_with(
    [
      input_with(parts, placeholder, styles),
      list_with(parts, [results], styles),
    ],
    styles,
  )
}

pub fn command_dialog(
  dialog_parts: h_dialog.Parts(msg),
  command_parts: h_command.Parts(msg),
  title: String,
  placeholder: String,
  empty_text: String,
) -> Node(msg) {
  case h_dialog.parts_mounted(dialog_parts) {
    False -> glui.column([])
    True ->
      dialog.content(dialog_parts, [
        dialog.header([dialog.title(dialog_parts, title)]),
        command(command_parts, placeholder, empty_text),
      ])
  }
}
