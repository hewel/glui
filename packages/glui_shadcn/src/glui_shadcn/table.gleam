import gleam/int
import gleam/list
import glui.{type Node}
import glui/data
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t
import glui_shadcn/typography

pub type Styles {
  Styles(
    root: List(Style),
    header: List(Style),
    body: List(Style),
    row: List(Style),
    head: List(Style),
    cell: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [], [])
}

/// Render a loaded page. Preferred column widths scroll horizontally on narrow screens.
pub fn table(
  id: String,
  empty: String,
  columns: List(data.Column(row, msg)),
  rows: List(data.Row(row)),
) -> Node(msg) {
  table_with(id, empty, columns, rows, styles())
}

pub fn table_with(
  id: String,
  empty: String,
  columns: List(data.Column(row, msg)),
  rows: List(data.Row(row)),
  styles: Styles,
) -> Node(msg) {
  let headings =
    list.map(columns, fn(column) {
      head(column.width, column.title) |> glui.style(styles.head)
    })
  let records = case rows {
    [] -> empty_rows(empty)
    _ -> [
      glui.keyed_list_by(
        items: rows,
        key: fn(record) { record.id },
        render: fn(record) {
          list.map(columns, fn(column) {
            cell(column.width, column.cell(record.value))
            |> glui.style(styles.cell)
          })
          |> row()
          |> glui.id(id <> "-row-" <> record.id)
          |> glui.style(styles.row)
        },
      )
      |> glui.style([s.stretch(), s.start(), s.w_percent(100)]),
    ]
  }
  let width =
    list.fold(columns, 0, fn(total, column) { total + int.max(1, column.width) })
  root(id, [
    glui.column([
      header(headings) |> glui.style(styles.header),
      body(records) |> glui.style(styles.body),
    ])
    |> glui.style([s.w_px(width), s.min_w_percent(100), s.stretch(), s.start()]),
  ])
  |> glui.style(styles.root)
}

pub fn root(id: String, children: List(Node(msg))) -> Node(msg) {
  glui.column(children)
  |> glui.id(id)
  |> glui.role("table")
  |> glui.tab_index(0)
  |> glui.style([
    s.w_percent(100),
    s.min_w(0),
    s.items_start(),
    s.start(),
    s.scroll(),
  ])
}

pub fn header(cells: List(Node(msg))) -> Node(msg) {
  glui.row(cells)
  |> glui.role("row")
  |> glui.style([
    s.h_px(t.control_height(t.Lg)),
    s.w_percent(100),
    s.start(),
    s.items_center(),
    t.bg(t.Muted),
    s.border_bottom_token(-1, t.color_token(t.BorderSubtle)),
    s.clip(),
  ])
}

pub fn body(rows: List(Node(msg))) -> Node(msg) {
  glui.column(rows)
  |> glui.role("rowgroup")
  |> glui.style([s.w_percent(100), s.start(), s.stretch()])
}

pub fn row(cells: List(Node(msg))) -> Node(msg) {
  data_row(cells, False)
  |> glui.style([s.h_px(t.control_height(t.Md)), s.w_percent(100)])
}

@internal
pub fn data_row(cells: List(Node(msg)), cursor: Bool) -> Node(msg) {
  let surface = case cursor {
    True -> t.Muted
    False -> t.Card
  }
  glui.row(cells)
  |> glui.role("row")
  |> glui.style([
    s.start(),
    s.items_center(),
    t.bg(surface),
    s.border_bottom_token(-1, t.color_token(t.BorderSubtle)),
    s.hover([t.bg(t.Accent)]),
    s.selected([t.bg(t.SelectedSurface)]),
    control.feedback(),
  ])
}

pub fn head(width: Int, label: String) -> Node(msg) {
  cell_box(width, header_text(label)) |> glui.role("columnheader")
}

@internal
pub fn header_text(label: String) -> Node(msg) {
  typography.small(label)
  |> glui.style([
    t.padding_x(t.Space3),
    s.text_px(t.text_px(t.TextXs)),
    t.text(t.MutedForeground),
    s.truncate(),
    s.shrink(),
  ])
}

pub fn cell(width: Int, content: Node(msg)) -> Node(msg) {
  cell_box(width, content) |> glui.role("cell")
}

@internal
pub fn cell_box(width: Int, content: Node(msg)) -> Node(msg) {
  glui.row([content |> glui.style([s.min_w(0), s.shrink(), s.truncate()])])
  |> glui.style([
    s.w_px(int.max(1, width)),
    s.min_w(0),
    s.grow(),
    s.shrink(),
    s.h_percent(100),
    s.start(),
    s.items_center(),
    s.clip(),
  ])
}

@internal
pub fn empty_rows(message: String) -> List(Node(msg)) {
  case message {
    "" -> []
    _ -> [typography.muted(message) |> glui.style([t.padding(t.Space4)])]
  }
}
