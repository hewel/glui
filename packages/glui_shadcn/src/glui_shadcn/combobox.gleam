import gleam/option.{Some}
import glui.{type Node}
import glui/headless/collection
import glui/headless/combobox as h_combobox
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/dialog
import glui_shadcn/dropdown_menu
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    root: List(Style),
    input_shell: List(Style),
    input: List(Style),
    trigger: List(Style),
    clear_button: List(Style),
    content: List(Style),
    item: List(Style),
    item_highlighted: List(Style),
    indicator: List(Style),
    empty: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [], [], [], [], [], [])
}

pub fn input(parts: h_combobox.Parts(msg), placeholder: String) -> Node(msg) {
  input_with(parts, placeholder, True, styles())
}

pub fn input_with(
  parts: h_combobox.Parts(msg),
  placeholder: String,
  clearable: Bool,
  styles: Styles,
) -> Node(msg) {
  let editor =
    h_combobox.input_node(parts, placeholder)
    |> glui.style([
      s.grow(),
      s.min_w(0),
      s.align_left(),
      s.h_px(t.control_height(t.Sm)),
      t.padding_x(t.Space2),
      s.border_px_token(0, t.color_token(t.Input)),
      t.bg(t.Background),
      t.text(t.Foreground),
      s.text_px(t.text_px(t.TextSm)),
      t.focus_visible(),
      control.disabled(),
      ..styles.input
    ])
  let chevron_angle = case h_combobox.parts_is_open(parts) {
    True -> 180
    False -> 0
  }
  let toggle =
    glui.row([
      dropdown_menu.icon("chevron_down", [
        s.rotate(chevron_angle),
        s.transition(m.Rotate, over: t.toggle),
      ]),
    ])
    |> glui.role("button")
    |> glui.label("Toggle options")
    |> glui.style([
      s.items_center(),
      s.center(),
      t.padding(t.Space2),
      t.rounded(t.RadiusSm),
      t.corners(),
      t.text(t.MutedForeground),
      s.hover([t.bg(t.Accent), t.text(t.Foreground)]),
      control.disabled(),
      control.feedback(),
      ..styles.trigger
    ])
  let trigger = h_combobox.trigger(parts)(toggle)
  let children = case clearable && h_combobox.parts_query(parts) != "" {
    False -> [editor, trigger]
    True -> {
      let clear =
        dialog.close_icon("Clear", [control.disabled(), ..styles.clear_button])
      [editor, h_combobox.clear(parts)(clear), trigger]
    }
  }
  glui.row(children)
  |> glui.style([
    s.w_percent(100),
    s.min_w(0),
    s.items_center(),
    s.min_h(10),
    t.padding_x(t.Space1),
    t.rounded(t.RadiusMd),
    t.corners(),
    t.border(t.Input),
    t.bg(t.Background),
    s.hover([t.border(t.BorderStrong)]),
    control.feedback(),
    ..styles.input_shell
  ])
  |> h_combobox.shell(parts)()
}

pub fn content(
  parts: h_combobox.Parts(msg),
  children: List(Node(msg)),
) -> Node(msg) {
  content_with(parts, children, styles())
}

pub fn content_with(
  parts: h_combobox.Parts(msg),
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  case h_combobox.parts_mounted(parts) {
    False -> glui.column([])
    True ->
      h_combobox.content_for(parts, h_combobox.shell_id(parts))(
        dropdown_menu.panel(children, [
          s.max_h(80),
          s.scroll(),
          ..styles.content
        ]),
      )
  }
}

pub fn item(parts: h_combobox.Parts(msg), item: collection.Item) -> Node(msg) {
  let row =
    h_combobox.Row(
      item,
      h_combobox.parts_selected(parts) == Some(item.id),
      h_combobox.parts_highlighted(parts) == Some(item.id),
      h_combobox.item(parts, item),
    )
  row_item(row, styles())
}

pub fn row_item(row: h_combobox.Row(msg), styles: Styles) -> Node(msg) {
  row_item_content(row, [dropdown_menu.item_label(row.item.label, [])], styles)
}

pub fn row_item_content(
  row: h_combobox.Row(msg),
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

pub fn empty(message: String) -> Node(msg) {
  empty_with(message, styles())
}

pub fn empty_with(message: String, styles: Styles) -> Node(msg) {
  glui.row([glui.text(message)])
  |> glui.style([
    s.center(),
    t.padding_y(t.Space6),
    t.text(t.MutedForeground),
    s.text_px(t.text_px(t.TextSm)),
    ..styles.empty
  ])
}

pub fn combobox(
  parts: h_combobox.Parts(msg),
  placeholder: String,
  empty_text: String,
) -> Node(msg) {
  combobox_with(parts, placeholder, empty_text, True, styles())
}

pub fn combobox_with(
  parts: h_combobox.Parts(msg),
  placeholder: String,
  empty_text: String,
  clearable: Bool,
  styles: Styles,
) -> Node(msg) {
  let shell = input_with(parts, placeholder, clearable, styles)
  let children = case h_combobox.parts_mounted(parts) {
    False -> [shell]
    True -> {
      let results = case h_combobox.is_empty(parts) {
        True -> empty_with(empty_text, styles)
        False ->
          glui.keyed_list_by(
            h_combobox.rows(parts),
            fn(row) { row.item.id },
            row_item(_, styles),
          )
          |> glui.style([
            s.stretch(),
            s.start(),
            s.w_percent(100),
            t.gap(t.Space1),
          ])
      }
      [shell, content_with(parts, [results], styles)]
    }
  }
  glui.column(children)
  |> glui.style([s.stretch(), s.start(), s.w_percent(100), ..styles.root])
}
