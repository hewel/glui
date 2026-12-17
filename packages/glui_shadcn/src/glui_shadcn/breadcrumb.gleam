import gleam/list
import glui.{type Node}
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Item(msg) {
  Link(id: String, label: String, on_press: msg)
  Current(label: String)
  Ellipsis
}

pub type Styles {
  Styles(
    root: List(Style),
    list: List(Style),
    item: List(Style),
    link: List(Style),
    current: List(Style),
    separator: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [], [])
}

pub fn breadcrumb(label: String, items: List(Item(msg))) -> Node(msg) {
  breadcrumb_with(label, items, styles())
}

pub fn breadcrumb_with(
  label: String,
  items: List(Item(msg)),
  styles: Styles,
) -> Node(msg) {
  let count = list.length(items)
  let parts =
    list.index_map(items, fn(item, index) {
      glui.row([part(item, styles)])
      |> glui.role("listitem")
      |> glui.pos_in_set(index + 1)
      |> glui.set_size(count)
      |> glui.style([s.items_center(), ..styles.item])
    })
  let separator =
    glui.text("/")
    |> glui.attr("a11y_hidden", "true")
    |> glui.style([t.text(t.MutedForeground), ..styles.separator])
  let trail =
    glui.row(list.intersperse(parts, separator))
    |> glui.role("list")
    |> glui.style([
      s.wrap(),
      s.start(),
      s.items_center(),
      t.gap(t.Space2),
      s.text_px(t.text_px(t.TextSm)),
      ..styles.list
    ])
  glui.row([trail])
  |> glui.role("navigation")
  |> glui.label(label)
  |> glui.style([s.w_percent(100), s.start(), s.items_center(), ..styles.root])
}

fn part(item: Item(msg), styles: Styles) -> Node(msg) {
  case item {
    Link(id, label, on_press) ->
      glui.text(label)
      |> glui.id(id)
      |> glui.role("link")
      |> glui.label(label)
      |> glui.tab_index(0)
      |> glui.on("click", fn(_) { on_press })
      |> glui.style([
        t.text(t.MutedForeground),
        s.hover([t.text(t.Foreground)]),
        t.focus_visible(),
        control.feedback(),
        ..styles.link
      ])
    Current(label) ->
      glui.text(label)
      |> glui.label(label)
      |> glui.selected(True)
      |> glui.style([
        t.text(t.Foreground),
        s.weight(t.weight_value(t.Medium)),
        ..styles.current
      ])
    Ellipsis ->
      glui.text("…")
      |> glui.attr("a11y_hidden", "true")
      |> glui.style([t.text(t.MutedForeground)])
  }
}
