import gleam/list
import glui.{type Node}
import glui/headless/accordion as headless
import glui/headless/collection
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    root: List(Style),
    item: List(Style),
    trigger: List(Style),
    content: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [])
}

/// Section IDs must be unique and nonblank.
pub fn connect(
  id: String,
  items: List(collection.Item),
  expanded: List(String),
  mode: headless.Mode,
  on_change: fn(List(String)) -> msg,
) -> headless.Parts(msg) {
  let assert Ok(entries) = collection.new(items)
  headless.connect(id, entries, expanded, mode, glui.Vertical, on_change)
}

pub fn root(
  parts: headless.Parts(msg),
  children: List(Node(msg)),
) -> Node(msg) {
  root_with(parts, children, styles())
}

pub fn root_with(
  parts: headless.Parts(msg),
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  headless.root(parts)(
    glui.style(glui.column(children), [
      s.stretch(),
      s.start(),
      s.w_percent(100),
      ..styles.root
    ]),
  )
}

pub fn item(children: List(Node(msg))) -> Node(msg) {
  item_with(children, styles())
}

pub fn item_with(children: List(Node(msg)), styles: Styles) -> Node(msg) {
  glui.column(children)
  |> glui.style([
    s.stretch(),
    s.start(),
    s.w_percent(100),
    s.border_bottom_token(1, t.color_token(t.Border)),
    ..styles.item
  ])
}

pub fn trigger(parts: headless.Parts(msg), item: collection.Item) -> Node(msg) {
  trigger_with(parts, item, [caption(item.label)], styles())
}

fn caption(label: String) -> Node(msg) {
  glui.text(label) |> glui.style([s.align_left(), s.min_w(0), s.shrink()])
}

pub fn trigger_with(
  parts: headless.Parts(msg),
  item: collection.Item,
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let angle = case headless.is_expanded(parts, item.id) {
    True -> 180
    False -> 0
  }
  let chevron =
    glui.column([])
    |> glui.attr("image", "icon:chevron_down")
    |> glui.style([
      t.text(t.MutedForeground),
      s.w_px(16),
      s.h_px(16),
      s.rotate(angle),
      s.transition(m.Rotate, over: t.toggle),
    ])
  let row =
    glui.row(list.append(children, [chevron]))
    |> glui.style([
      s.w_percent(100),
      s.min_w(0),
      s.items_center(),
      s.between(),
      t.gap(t.Space2),
      t.padding_y(t.Space4),
      t.text(t.Foreground),
      s.text_px(t.text_px(t.TextSm)),
      s.weight(t.weight_value(t.Medium)),
      control.feedback(),
      s.hover([t.bg(t.Accent)]),
      t.focus_visible(),
      control.disabled(),
      ..styles.trigger
    ])
  headless.trigger(parts, item)(row)
}

pub fn content(
  parts: headless.Parts(msg),
  item_id: String,
  children: List(Node(msg)),
) -> Node(msg) {
  content_with(parts, item_id, children, styles())
}

pub fn content_with(
  parts: headless.Parts(msg),
  item_id: String,
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let expanded = headless.is_expanded(parts, item_id)
  let body =
    glui.style(glui.column(children), [
      s.stretch(),
      s.start(),
      s.w_percent(100),
      t.gap(t.Space2),
      t.padding_y(t.Space2),
      s.text_px(t.text_px(t.TextSm)),
      s.collapse(open: expanded, over: t.enter),
      ..styles.content
    ])
    |> glui.inert(!expanded)
  headless.content(parts, item_id)(body)
}

pub fn accordion(
  id: String,
  sections: List(#(collection.Item, List(Node(msg)))),
  expanded: List(String),
  mode: headless.Mode,
  on_change: fn(List(String)) -> msg,
) -> Node(msg) {
  accordion_with(id, sections, expanded, mode, on_change, styles())
}

pub fn accordion_with(
  id: String,
  sections: List(#(collection.Item, List(Node(msg)))),
  expanded: List(String),
  mode: headless.Mode,
  on_change: fn(List(String)) -> msg,
  styles: Styles,
) -> Node(msg) {
  let parts =
    connect(
      id,
      list.map(sections, fn(section) { section.0 }),
      expanded,
      mode,
      on_change,
    )
  let children =
    list.map(sections, fn(section) {
      let #(entry, body) = section
      item_with(
        [
          trigger_with(parts, entry, [caption(entry.label)], styles),
          content_with(parts, entry.id, body, styles),
        ],
        styles,
      )
    })
  root_with(parts, children, styles)
}
