import gleam/list
import gleam/option.{type Option, None, Some}
import glui.{type Node}
import glui/headless/collection
import glui/headless/radio_group as headless
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/tokens as t

pub type Item(value) {
  Item(
    id: String,
    value: value,
    label: String,
    description: Option(String),
    disabled: Bool,
  )
}

pub fn item(id: String, value: value, label: String) -> Item(value) {
  Item(id, value, label, None, False)
}

pub type Styles {
  Styles(
    root: List(Style),
    item: List(Style),
    indicator: List(Style),
    dot: List(Style),
    label: List(Style),
    description: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [], [])
}

fn entry(choice: Item(value)) -> collection.Item {
  collection.Item(choice.id, choice.label, choice.disabled)
}

/// Item IDs must be unique and nonblank. Selection and changes use those IDs.
pub fn connect(
  id: String,
  items: List(Item(value)),
  selected: Option(String),
  disabled: Bool,
  on_change: fn(String) -> msg,
  orientation: glui.Orientation,
  rtl: Bool,
) -> headless.Parts(msg) {
  let assert Ok(entries) = collection.new(list.map(items, entry))
  headless.connect(headless.Config(
    id,
    entries,
    selected,
    orientation,
    rtl,
    disabled,
    on_change,
  ))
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
    glui.column(children)
    |> glui.label(label)
    |> glui.style([
      direction,
      s.items_start(),
      s.start(),
      t.gap(t.Space3),
      ..styles.root
    ])
  headless.root(parts)(group)
}

pub fn item_node(
  parts: headless.Parts(msg),
  choice: Item(value),
  content: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let selected = headless.is_selected(parts, choice.id)
  let #(border, children) = case selected {
    False -> #(t.Input, [])
    True -> #(t.Primary, [
      glui.style(glui.column([]), [
        s.w_px(8),
        s.h_px(8),
        t.rounded(t.RadiusFull),
        t.bg(t.Primary),
        s.enter_from([m.scale(40), m.opacity(0)], over: t.toggle),
        ..styles.dot
      ]),
    ])
  }
  let indicator =
    glui.column(children)
    |> glui.style([
      s.w_px(16),
      s.h_px(16),
      s.items_center(),
      s.center(),
      t.rounded(t.RadiusFull),
      t.border(border),
      s.transition(m.BorderColor, over: t.feedback),
      ..styles.indicator
    ])
  let row =
    glui.row([indicator, ..content])
    |> glui.style([
      s.start(),
      s.min_w(0),
      s.items_center(),
      t.gap(t.Space2),
      t.rounded(t.RadiusXs),
      t.corners(),
      t.focus_visible(),
      s.disabled([s.opacity(50)]),
      ..styles.item
    ])
  headless.item(parts, entry(choice))(row)
}

pub fn radio_group(
  id: String,
  label: String,
  items: List(Item(value)),
  selected: Option(String),
  disabled: Bool,
  on_change: fn(String) -> msg,
) -> Node(msg) {
  radio_group_with(
    id,
    label,
    items,
    selected,
    disabled,
    on_change,
    glui.Vertical,
    False,
    styles(),
  )
}

pub fn radio_group_with(
  id: String,
  label: String,
  items: List(Item(value)),
  selected: Option(String),
  disabled: Bool,
  on_change: fn(String) -> msg,
  orientation: glui.Orientation,
  rtl: Bool,
  styles: Styles,
) -> Node(msg) {
  let parts =
    connect(id, items, selected, disabled, on_change, orientation, rtl)
  let children =
    list.map(items, fn(choice) {
      let title =
        glui.style(glui.text(choice.label), [
          s.align_left(),
          s.text_wrap(),
          t.text(t.Foreground),
          s.text_px(t.text_px(t.TextSm)),
          s.weight(t.weight_value(t.Medium)),
          ..styles.label
        ])
      let body = case choice.description {
        None -> title
        Some(text) ->
          glui.column([
            title,
            glui.style(glui.text(text), [
              s.align_left(),
              s.text_wrap(),
              t.text(t.MutedForeground),
              s.text_px(t.text_px(t.TextSm)),
              ..styles.description
            ]),
          ])
          |> glui.style([s.stretch(), s.start(), s.min_w(0)])
      }
      item_node(parts, choice, [body], styles)
    })
  root(parts, label, children, orientation, rtl, styles)
}
