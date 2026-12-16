//// Data views built from ordinary UI nodes. Keep records, sort order and
//// selection in the caller's model; virtual views ask for visible indexes only.

import gleam/dict.{type Dict}
import gleam/float
import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import glui
import glui/components as c
import glui/i18n
import glui/style as s

/// A fixed-height viewport over a zero-based index space.
pub opaque type Viewport {
  Viewport(total: Int, offset: Int, height: Int, row_height: Int)
}

/// Create a viewport. Sizes and offset use logical pixels. The offset is
/// clamped so the last row cannot scroll past the bottom edge.
pub fn viewport(
  total: Int,
  offset: Int,
  height: Int,
  row_height: Int,
) -> Viewport {
  let total = int.max(0, total)
  let height = int.max(0, height)
  let row_height = int.max(1, row_height)
  let limit = int.max(0, total * row_height - height)
  Viewport(total, int.max(0, int.min(offset, limit)), height, row_height)
}

/// Return the clamped scroll offset, in logical pixels.
pub fn offset(window: Viewport) -> Int {
  window.offset
}

/// Move by a pixel delta; positive values scroll down.
pub fn scroll(window: Viewport, delta: Int) -> Viewport {
  viewport(
    window.total,
    window.offset + delta,
    window.height,
    window.row_height,
  )
}

/// Return the visible half-open interval, including partially visible rows.
pub fn visible(window: Viewport) -> #(Int, Int) {
  let first = window.offset / window.row_height
  let last = case window.height {
    0 -> first
    _ ->
      int.min(
        window.total,
        ceil_div(window.offset + window.height, window.row_height),
      )
  }
  #(first, last)
}

/// Return how many whole rows constitute a keyboard page (at least one).
pub fn page_rows(window: Viewport) -> Int {
  int.max(1, window.height / window.row_height)
}

/// Scroll just far enough to reveal a row. If it is taller than the viewport,
/// align its start instead of attempting to reveal both edges.
pub fn reveal(window: Viewport, index: Int) -> Viewport {
  let start = index * window.row_height
  let end = start + window.row_height
  let next = case start < window.offset || window.row_height > window.height {
    True -> start
    False -> int.max(window.offset, end - window.height)
  }
  viewport(window.total, next, window.height, window.row_height)
}

/// Keyboard steps used by the data grid and reusable browse handler.
pub type Navigation {
  Up
  Down
  Left
  Right
  PageUp
  PageDown
  First
  Last
}

/// Apply a keyboard step in row-major order. `columns` is one for lists and
/// data grids, or the number of cards per row in a virtual grid.
pub fn navigate(
  current: Int,
  step: Navigation,
  total: Int,
  columns: Int,
  window: Viewport,
) -> Int {
  let columns = lane_count(columns)
  let next = case step {
    Left -> current - 1
    Right -> current + 1
    First -> 0
    Last -> total - 1
    Up -> move_vertical(current, total, columns, -1)
    Down -> move_vertical(current, total, columns, 1)
    PageUp -> move_vertical(current, total, columns, 0 - page_rows(window))
    PageDown -> move_vertical(current, total, columns, page_rows(window))
  }
  int.max(0, int.min(next, total - 1))
}

fn move_vertical(current: Int, total: Int, columns: Int, stride: Int) -> Int {
  let last_row = ceil_div(total, columns) - 1
  let row = int.max(0, int.min(last_row, current / columns + stride))
  row * columns + current % columns
}

/// Keyboard intent for a focusable data viewport.
pub type BrowseAction {
  Move(Navigation)
  ToggleCurrent
  IgnoreKey
}

/// Make a viewport one tab stop. Arrows, Page Up/Down, Home/End and Space
/// send intents; unrecognized keys retain default behavior.
pub fn on_browse(
  node: glui.Node(msg),
  on_action: fn(BrowseAction) -> msg,
) -> glui.Node(msg) {
  node
  |> glui.tab_index(0)
  |> glui.listen("key_down", False, fn(key) {
    let action = case key {
      "ArrowUp" -> Move(Up)
      "ArrowDown" -> Move(Down)
      "ArrowLeft" -> Move(Left)
      "ArrowRight" -> Move(Right)
      "PageUp" -> Move(PageUp)
      "PageDown" -> Move(PageDown)
      "Home" | "Ctrl+Home" -> Move(First)
      "End" | "Ctrl+End" -> Move(Last)
      "Space" | "Ctrl+Space" -> ToggleCurrent
      _ -> IgnoreKey
    }
    #(on_action(action), action != IgnoreKey)
  })
}

/// Render intersecting rows keyed by absolute index. Use `keyed_virtual_list`
/// if records can move between indexes.
pub fn virtual_list(
  id: String,
  window: Viewport,
  render: fn(Int) -> glui.Node(msg),
  on_wheel: fn(Int) -> msg,
) -> glui.Node(msg) {
  let #(first, last) = visible(window)
  let rows =
    glui.keyed_list(
      items: generate(first, last, fn(i) { i }),
      key: fn(i) { i },
      render: fn(i) { fixed_row(render(i), window.row_height) },
    )
  fixed_window(id, window, first, rows, on_wheel) |> glui.role("list")
}

/// Use a unique, stable record key so a visible row can move without remounting.
pub fn keyed_virtual_list(
  id: String,
  window: Viewport,
  key: fn(Int) -> String,
  render: fn(Int) -> glui.Node(msg),
  on_wheel: fn(Int) -> msg,
) -> glui.Node(msg) {
  let #(first, last) = visible(window)
  let rows =
    glui.keyed_list_by(
      items: generate(first, last, fn(i) { i }),
      key: key,
      render: fn(i) { fixed_row(render(i), window.row_height) },
    )
  fixed_window(id, window, first, rows, on_wheel) |> glui.role("list")
}

/// A reusable prefix index. Rebuild only when keys or heights change.
pub opaque type VariableViewport {
  VariableViewport(
    rows: Dict(Int, Span),
    starts: Dict(String, Int),
    content: Int,
    offset: Int,
    height: Int,
  )
}

type Span {
  Span(key: String, start: Int, height: Int)
}

/// Supply unique keys and measured or estimated logical pixel heights in display
/// order. Every item occupies at least one pixel.
pub fn variable_viewport(
  items: List(#(String, Int)),
  offset: Int,
  height: Int,
) -> VariableViewport {
  let #(rows, starts, content) =
    list.fold(items, #(dict.new(), dict.new(), 0), fn(acc, item) {
      let #(rows, starts, start) = acc
      let #(key, pixels) = item
      let pixels = int.max(1, pixels)
      #(
        dict.insert(rows, dict.size(rows), Span(key, start, pixels)),
        dict.insert(starts, key, start),
        start + pixels,
      )
    })
  VariableViewport(rows, starts, content, 0, int.max(0, height))
  |> variable_scroll(offset)
}

/// Return the clamped scroll offset in logical pixels.
pub fn variable_offset(window: VariableViewport) -> Int {
  window.offset
}

/// Move without rebuilding the prefix index.
pub fn variable_scroll(
  window: VariableViewport,
  delta: Int,
) -> VariableViewport {
  let limit = int.max(0, window.content - window.height)
  VariableViewport(..window, offset: int.clamp(window.offset + delta, 0, limit))
}

// Find the first row whose exclusive end exceeds the pixel, or the sentinel.
fn row_at(rows: Dict(Int, Span), pixel: Int, low: Int, high: Int) -> Int {
  case low >= high {
    True -> low
    False -> {
      let mid = low + { high - low } / 2
      let assert Ok(span) = dict.get(rows, mid)
      case span.start + span.height <= pixel {
        True -> row_at(rows, pixel, mid + 1, high)
        False -> row_at(rows, pixel, low, mid)
      }
    }
  }
}

/// Binary search the half-open visible range in O(log N), including partial rows.
pub fn variable_visible(window: VariableViewport) -> #(Int, Int) {
  let total = dict.size(window.rows)
  let first = row_at(window.rows, window.offset, 0, total)
  case window.height {
    0 -> #(first, first)
    _ -> {
      let end = window.offset + window.height
      let last = case end >= window.content {
        True -> total
        False -> row_at(window.rows, end - 1, first, total) + 1
      }
      #(first, last)
    }
  }
}

/// Keep the first visible key at its former screen position, subject to scroll
/// bounds. If it disappeared, keep the previous absolute offset instead.
pub fn anchor_scroll(
  previous: VariableViewport,
  next: VariableViewport,
) -> VariableViewport {
  let first =
    row_at(previous.rows, previous.offset, 0, dict.size(previous.rows))
  let shift = case dict.get(previous.rows, first) {
    Ok(span) ->
      case dict.get(next.starts, span.key) {
        Ok(start) -> start - span.start
        Error(_) -> 0
      }
    Error(_) -> 0
  }
  variable_scroll(next, previous.offset + shift - next.offset)
}

/// Mount only intersecting rows. The renderer receives current display indexes.
pub fn variable_virtual_list(
  id: String,
  window: VariableViewport,
  render: fn(Int) -> glui.Node(msg),
  on_wheel: fn(Int) -> msg,
) -> glui.Node(msg) {
  let #(first, last) = variable_visible(window)
  let items =
    generate(first, last, fn(i) {
      let assert Ok(span) = dict.get(window.rows, i)
      #(i, span)
    })
  let start = case items {
    [] -> 0
    [#(_, span), ..] -> span.start
  }
  let rows =
    glui.keyed_list_by(
      items: items,
      key: fn(item) { item.1.key },
      render: fn(item) { fixed_row(render(item.0), item.1.height) },
    )
  clipped_window(
    id,
    window.height,
    window.offset,
    window.content,
    start,
    rows,
    on_wheel,
  )
  |> glui.role("list")
}

/// Return the number of visual rows needed for `total` cards.
pub fn grid_rows(total: Int, columns: Int) -> Int {
  ceil_div(total, lane_count(columns))
}

/// Render visible rows of an equal-width card grid. Construct the viewport
/// with `grid_rows(total, columns)`; `render` receives item indexes, not rows.
/// Lane count is clamped to the layout engine's range, 1–64.
pub fn virtual_grid(
  id: String,
  window: Viewport,
  total: Int,
  columns: Int,
  render: fn(Int) -> glui.Node(msg),
  on_wheel: fn(Int) -> msg,
) -> glui.Node(msg) {
  let columns = lane_count(columns)
  let window =
    viewport(
      grid_rows(total, columns),
      window.offset,
      window.height,
      window.row_height,
    )
  virtual_list(
    id,
    window,
    fn(line) {
      let start = line * columns
      let end = int.min(total, start + columns)
      glui.row(generate(start, end, render)) |> glui.style([s.grid(columns)])
    },
    on_wheel,
  )
}

fn fixed_row(node: glui.Node(msg), height: Int) -> glui.Node(msg) {
  node |> glui.style([s.h_px(height), s.w_percent(100)])
}

fn fixed_window(
  id: String,
  window: Viewport,
  first: Int,
  rows: glui.Node(msg),
  on_wheel: fn(Int) -> msg,
) -> glui.Node(msg) {
  clipped_window(
    id,
    window.height,
    window.offset,
    window.total * window.row_height,
    first * window.row_height,
    rows,
    on_wheel,
  )
}

fn clipped_window(
  id: String,
  view_height: Int,
  offset: Int,
  content: Int,
  start: Int,
  rows: glui.Node(msg),
  on_wheel: fn(Int) -> msg,
) -> glui.Node(msg) {
  let scrollbar = case content > view_height && view_height > 1 {
    False -> []
    True -> {
      let height =
        int.min(
          view_height - 1,
          int.max(28, view_height * view_height / content),
        )
      let travel = view_height - height
      let limit = content - view_height
      let y = { offset * travel + limit / 2 } / limit
      let move = fn(start) {
        let target =
          { int.clamp(start, 0, travel) * limit + travel / 2 } / travel
        on_wheel(target - offset)
      }
      let jump = fn(raw) {
        case string.split(raw, ",") {
          [_, point, ..] -> {
            let axis = case float.parse(point) {
              Ok(value) -> float.round(value)
              Error(_) -> parse_int(point)
            }
            move(axis - height / 2)
          }
          _ -> on_wheel(0)
        }
      }
      [
        glui.row([])
          |> glui.id(id <> "-track")
          |> glui.attr("cursor", "default")
          |> glui.on("pointer_down", jump)
          |> glui.listen("drag", False, fn(raw) { #(jump(raw), True) })
          |> glui.style([
            s.absolute(),
            s.top(0),
            s.bottom(0),
            s.right(0),
            s.w_px(12),
          ]),
        glui.row([])
          |> glui.id(id <> "-thumb")
          |> glui.attr("cursor", "default")
          |> glui.listen("drag", False, fn(raw) {
            // Both coordinates are local to the thumb, which moves between events.
            case string.split(raw, ",") {
              [_, point, _, _, _, origin] -> #(
                move(y + parse_int(point) - parse_int(origin)),
                True,
              )
              _ -> #(on_wheel(0), False)
            }
          })
          |> glui.style([
            s.absolute(),
            s.right(3),
            s.top(y),
            s.w_px(6),
            s.h_px(height),
            s.rounded_px(3),
            s.bg_token_alpha("muted", 58),
            s.hover([s.bg_token_alpha("muted", 84)]),
            s.active([s.bg_token_alpha("text", 68)]),
          ]),
      ]
    }
  }
  c.stack([
    rows
      |> glui.style([
        s.w_percent(100),
        s.start(),
        s.stretch(),
        s.translate(0, start - offset),
      ]),
    ..scrollbar
  ])
  |> glui.id(id)
  |> glui.style([
    s.h_px(view_height),
    s.w_percent(100),
    s.start(),
    s.stretch(),
    s.clip(),
  ])
  |> glui.listen("wheel", False, fn(raw) {
    let delta = case string.split_once(raw, ",") {
      Ok(#(_, dy)) -> parse_int(dy)
      Error(_) -> 0
    }
    let limit = int.max(0, content - view_height)
    #(on_wheel(delta), int.clamp(offset + delta, 0, limit) != offset)
  })
}

/// Identity is stable across reorderings. Use a unique ID within each view;
/// interactive row IDs are prefixed with the widget ID.
pub type Row(row) {
  Row(id: String, value: row)
}

/// Define a column with its stable ID, header label, preferred logical width
/// and cell renderer. Narrow layouts share shrinkage among columns.
pub type Column(row, msg) {
  Column(id: String, title: String, width: Int, cell: fn(row) -> glui.Node(msg))
}

/// Render a read-only table from a small, already loaded list of rows.
/// Columns keep their minimum widths in narrow windows; scroll horizontally
/// to see remaining columns. For large sources, pass one `page` or a grid.
pub fn table(
  t: i18n.Translator,
  id: String,
  columns: List(Column(row, msg)),
  rows: List(Row(row)),
) -> glui.Node(msg) {
  let header =
    header_line(
      list.map(columns, fn(column) {
        cell_box(column.width, header_text(column.title))
        |> glui.role("columnheader")
      }),
    )
  let body = case rows {
    [] -> [empty_rows(i18n.text_or(t, "glui-data.empty", "No records", []))]
    _ ->
      list.map(rows, fn(row) {
        glui.row(row_cells(columns, row.value, "cell"))
        |> glui.role("row")
        |> glui.id(id <> "-row-" <> row.id)
        |> decorate_row(False)
        |> fixed_row(40)
      })
  }
  let width =
    list.fold(columns, 0, fn(total, column) { total + int.max(1, column.width) })
  glui.column([
    glui.column([header, ..body])
    |> glui.style([s.w_px(width), s.min_w_percent(100), s.stretch(), s.start()]),
  ])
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

/// Direction for a column sort. Sorting itself is owned by the data provider.
pub type Direction {
  Ascending
  Descending
}

/// Active sort column and direction.
pub type Sort {
  Sort(column: String, direction: Direction)
}

/// Choose ascending for a new column; reverse the current column otherwise.
pub fn next_sort(previous: Option(Sort), column: String) -> Sort {
  case previous {
    Some(Sort(current, Ascending)) if current == column ->
      Sort(column, Descending)
    _ -> Sort(column, Ascending)
  }
}

/// Loaded row and its controlled selection flag. Selection should be stored
/// by row identity, not by a mutable position in the sort order.
pub type GridRow(row) {
  GridRow(row: Row(row), selected: Bool)
}

/// Intents from an interactive grid. Drag deltas are relative to press; save
/// the original requested width on BeginResize, not on each DragResize.
pub type GridAction {
  Browse(BrowseAction)
  BodyBlur
  Scroll(Int)
  ToggleAt(Int)
  SortBy(String)
  BeginResize(String)
  DragResize(String, Int)
  StepResize(String, Int)
  EndResize
  IgnoreGridAction
}

/// Controlled data grid configuration. `cursor` is a display index, separate
/// from selection. `focus` requests focus on the stable body tab stop.
pub type Grid(row, msg) {
  Grid(
    id: String,
    window: Viewport,
    columns: List(Column(row, msg)),
    sortable: List(String),
    sort: Option(Sort),
    cursor: Int,
    focus: Bool,
    load: fn(Int) -> GridRow(row),
    on_action: fn(GridAction) -> msg,
  )
}

/// Render an interactive table with sticky headers, sortable controls,
/// keyboard and pointer resize handles, and independently selected rows.
pub fn data_grid(t: i18n.Translator, grid: Grid(row, msg)) -> glui.Node(msg) {
  let send = grid.on_action
  let header =
    header_line([
      selection_gutter(t),
      ..list.map(grid.columns, fn(column) { grid_header(t, grid, column) })
    ])
  let #(first, last) = visible(grid.window)
  let rows = case grid.window.total {
    0 ->
      glui.column([
        empty_rows(i18n.text_or(t, "glui-data.empty", "No records", [])),
      ])
    _ ->
      glui.keyed_list_by(
        items: generate(first, last, fn(i) { #(i, grid.load(i)) }),
        key: fn(item) { item.1.row.id },
        render: fn(item) { grid_row(grid, item.0, item.1) },
      )
  }
  let body =
    fixed_window(grid.id <> "-rows", grid.window, first, rows, fn(delta) {
      send(Scroll(delta))
    })
    |> glui.role("group")
    |> glui.label(i18n.text_or(t, "glui-data.rows", "Data rows", []))
    |> glui.focus(grid.focus)
    |> glui.on("blur", fn(_) { send(BodyBlur) })
    |> on_browse(fn(action) { send(Browse(action)) })
  glui.column([header, body])
  |> glui.id(grid.id)
  |> glui.role("grid")
  |> table_layout()
}

fn grid_header(
  t: i18n.Translator,
  grid: Grid(row, msg),
  column: Column(row, msg),
) -> glui.Node(msg) {
  let send = grid.on_action
  let key = column.id
  let args = [#("title", i18n.Text(column.title))]
  let #(sort_key, fallback, indicator) = case grid.sort {
    Some(Sort(id, direction)) if id == column.id -> {
      let #(sort_key, fallback, glyph) = case direction {
        Ascending -> #(
          "glui-data.sort-ascending",
          "{title}, ascending, toggle sort",
          "chevron_up",
        )
        Descending -> #(
          "glui-data.sort-descending",
          "{title}, descending, toggle sort",
          "chevron_down",
        )
      }
      #(sort_key, fallback, [
        c.icon(glyph, "")
        |> glui.style([s.w(4), s.h(4), s.text_token("accent")]),
      ])
    }
    _ -> #("glui-data.sort", "{title}, toggle sort", [])
  }
  let title = case list.contains(grid.sortable, column.id) {
    True ->
      glui.row([header_text(column.title), ..indicator])
      |> glui.id(grid.id <> "-sort-" <> column.id)
      |> glui.label(i18n.text_or(t, sort_key, fallback, args))
      |> glui.role("button")
      |> glui.tab_index(0)
      |> glui.on("click", fn(_) { send(SortBy(key)) })
      |> glui.style([
        s.items_center(),
        s.start(),
        s.gap(1),
        s.h(10),
        s.hover([s.bg_token("hover")]),
        s.active([s.bg_token("control_pressed")]),
        s.focus_visible([s.ring_inset_token(2, "focus_ring")]),
        s.clip(),
      ])
    False -> header_text(column.title)
  }
  glui.row([
    title |> glui.style([s.grow(), s.shrink(), s.min_w(0)]),
    resize_handle(
      grid.id <> "-resize-" <> key,
      key,
      i18n.text_or(
        t,
        "glui-data.resize-column",
        "Resize {title} column using the left and right arrow keys",
        args,
      ),
      send,
    ),
  ])
  |> glui.role("columnheader")
  |> glui.style([
    s.w_px(int.max(1, column.width)),
    s.min_w(0),
    s.grow(),
    s.shrink(),
    s.items_center(),
    s.clip(),
  ])
}

fn resize_handle(
  id: String,
  column: String,
  title: String,
  send: fn(GridAction) -> msg,
) -> glui.Node(msg) {
  glui.row([
    glui.column([]) |> glui.style([s.w_px(1), s.h(5), s.bg_token("border")]),
  ])
  |> glui.id(id)
  |> glui.label(title)
  |> glui.attr("cursor", "col-resize")
  |> glui.role("separator")
  |> glui.tab_index(0)
  |> glui.on("pointer_down", fn(_) { send(BeginResize(column)) })
  |> glui.on("pointer_up", fn(_) { send(EndResize) })
  |> glui.on("pointer_cancel", fn(_) { send(EndResize) })
  |> glui.listen("drag", False, fn(raw) {
    let action = case string.split(raw, ",") {
      [_, _, dx, _, _, _] ->
        case int.parse(dx) {
          Ok(delta) -> DragResize(column, delta)
          Error(_) -> IgnoreGridAction
        }
      _ -> IgnoreGridAction
    }
    #(send(action), action != IgnoreGridAction)
  })
  |> glui.listen("key_down", False, fn(key) {
    let action = case key {
      "ArrowLeft" -> StepResize(column, -16)
      "ArrowRight" -> StepResize(column, 16)
      _ -> IgnoreGridAction
    }
    #(send(action), action != IgnoreGridAction)
  })
  |> glui.style([
    s.w(10),
    s.h(10),
    s.center(),
    s.items_center(),
    s.rounded_px(6),
    s.hover([s.bg_token("hover")]),
    s.active([s.bg_token("control_pressed")]),
    s.focus_visible([s.ring_inset_token(2, "focus_ring")]),
  ])
}

fn grid_row(
  grid: Grid(row, msg),
  index: Int,
  item: GridRow(row),
) -> glui.Node(msg) {
  let GridRow(row, selected) = item
  let send = grid.on_action
  let toggle =
    glui.row(case selected {
      True -> [c.icon("check", "") |> glui.style([s.w(4), s.h(4)])]
      False -> []
    })
    |> glui.style([
      s.w_px(18),
      s.h_px(18),
      s.rounded_px(5),
      s.center(),
      s.items_center(),
      s.border_px_token(1, "border_strong"),
      s.checked([s.bg_token("accent"), s.text_token("on_accent")]),
    ])
    |> glui.checked(selected)
  let cursor = grid.cursor == index
  let gutter =
    glui.row([toggle])
    |> glui.role("gridcell")
    |> gutter_style()
    |> glui.style(case cursor {
      True -> [s.border_left_token(3, "accent"), s.padding(0, 3, 0, 0)]
      False -> []
    })
  glui.row([gutter, ..row_cells(grid.columns, row.value, "gridcell")])
  |> glui.id(grid.id <> "-row-" <> row.id)
  |> glui.role("row")
  |> glui.selected(selected)
  |> glui.tab_index(-1)
  |> glui.on("click", fn(_) { send(ToggleAt(index)) })
  |> decorate_row(cursor)
  |> fixed_row(grid.window.row_height)
}

fn gutter_style(node: glui.Node(msg)) -> glui.Node(msg) {
  node |> glui.style([s.w(12), s.h_percent(100), s.center(), s.items_center()])
}

fn selection_gutter(t: i18n.Translator) -> glui.Node(msg) {
  glui.row([])
  |> glui.role("columnheader")
  |> glui.label(i18n.text_or(t, "glui-data.select", "Select", []))
  |> gutter_style()
}

fn table_layout(node: glui.Node(msg)) -> glui.Node(msg) {
  node
  |> glui.style([
    s.w_percent(100),
    s.stretch(),
    s.start(),
    s.min_w(0),
    s.clip(),
  ])
}

fn header_line(cells: List(glui.Node(msg))) -> glui.Node(msg) {
  glui.row(cells)
  |> glui.role("row")
  |> fixed_row(44)
  |> glui.style([
    s.start(),
    s.items_center(),
    s.bg_token("subtle"),
    s.border_bottom_token(-1, "border_subtle"),
    s.clip(),
  ])
}

fn header_text(label: String) -> glui.Node(msg) {
  c.label(label)
  |> glui.style([
    s.px(3),
    s.text_px(12),
    s.text_token("muted"),
    s.truncate(),
    s.shrink(),
  ])
}

fn cell_box(width: Int, node: glui.Node(msg)) -> glui.Node(msg) {
  glui.row([node |> glui.style([s.min_w(0), s.shrink(), s.truncate()])])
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

fn row_cells(
  columns: List(Column(row, msg)),
  row: row,
  role: String,
) -> List(glui.Node(msg)) {
  list.map(columns, fn(column) {
    cell_box(column.width, column.cell(row)) |> glui.role(role)
  })
}

fn decorate_row(node: glui.Node(msg), cursor: Bool) -> glui.Node(msg) {
  let surface = case cursor {
    True -> "subtle"
    False -> "panel"
  }
  node
  |> glui.style([
    s.start(),
    s.items_center(),
    s.bg_token(surface),
    s.border_bottom_token(-1, "border_subtle"),
    s.hover([s.bg_token("hover")]),
    s.selected([s.bg_token("selected_surface")]),
  ])
}

fn empty_rows(message: String) -> glui.Node(msg) {
  c.text(message) |> glui.style([s.p(4), s.text_token("muted")])
}

/// A clamped, zero-based page and its half-open interval in the source. An
/// empty source has count 0 and index, start and end 0.
pub type Page {
  Page(index: Int, count: Int, start: Int, end: Int, total: Int)
}

/// Calculate a page without slicing or materializing any rows.
pub fn page(total: Int, requested_page: Int, page_size: Int) -> Page {
  let total = int.max(0, total)
  let size = int.max(1, page_size)
  let count = ceil_div(total, size)
  let index = int.max(0, int.min(requested_page, count - 1))
  let start = index * size
  Page(index, count, start, start + int.min(size, total - start), total)
}

/// Materialize just one page from an indexed source. `load` receives an
/// absolute source index, and is not called if the page is empty.
pub fn page_items(page: Page, load: fn(Int) -> item) -> List(item) {
  generate(page.start, page.end, load)
}

/// Render one set of page controls; clicks emit zero-based page indexes.
pub fn pagination(
  t: i18n.Translator,
  id: String,
  page: Page,
  on_page: fn(Int) -> msg,
) -> glui.Node(msg) {
  let first = page.index == 0
  let last = page.index + 1 >= page.count
  let current = case page.count {
    0 -> 0
    _ -> page.index + 1
  }
  c.row([
    c.compact_button(
      id <> "-first",
      i18n.text_or(t, "glui-pagination.first", "First page", []),
      c.Quiet,
      first,
      on_page(0),
    ),
    c.compact_button(
      id <> "-previous",
      i18n.text_or(t, "glui-pagination.previous", "Previous page", []),
      c.Quiet,
      first,
      on_page(page.index - 1),
    ),
    c.muted(
      i18n.text_or(t, "glui-pagination.summary", "{current} / {total}", [
        #("current", i18n.Integer(current)),
        #("total", i18n.Integer(page.count)),
      ]),
    )
      |> glui.style([s.tabular_nums(), s.px(2), s.nowrap()]),
    c.compact_button(
      id <> "-next",
      i18n.text_or(t, "glui-pagination.next", "Next page", []),
      c.Quiet,
      last,
      on_page(page.index + 1),
    ),
    c.compact_button(
      id <> "-last",
      i18n.text_or(t, "glui-pagination.last", "Last page", []),
      c.Quiet,
      last,
      on_page(page.count - 1),
    ),
  ])
  |> glui.id(id)
  |> glui.role("navigation")
  |> glui.label(i18n.text_or(t, "glui-pagination.label", "Pagination", []))
  |> glui.style([s.gap(1), s.wrap()])
}

/// A tree item with a stable, unique identity and its direct children. An
/// empty child list makes a leaf; branches are visited only while expanded.
pub type TreeItem {
  TreeItem(id: String, label: String, children: List(TreeItem))
}

/// A controlled tree action. Selecting a node also makes it the roving tab
/// stop. Expansion never changes the caller's data source.
pub type TreeAction {
  ChooseNode(String)
  SetExpanded(String, Bool)
  IgnoreTreeAction
}

type Branch {
  Branch(item: TreeItem, depth: Int, parent: Option(String), open: Bool)
}

/// Render a collapsible tree with roving focus, arrow keys and Home/End. Tell
/// the view which branches are expanded and which visible item is active.
pub fn tree_view(
  t: i18n.Translator,
  id: String,
  roots: List(TreeItem),
  expanded: fn(String) -> Bool,
  active: Option(String),
  on_action: fn(TreeAction) -> msg,
) -> glui.Node(msg) {
  let branches = collect_branches(roots, expanded, 0, None, []) |> list.reverse
  let nodes = case branches {
    [] -> [empty_rows(i18n.text_or(t, "glui-tree.empty", "No folders", []))]
    [first, ..] -> {
      let current = case active {
        Some(item) ->
          case list.any(branches, fn(branch) { branch.item.id == item }) {
            True -> item
            False -> first.item.id
          }
        None -> first.item.id
      }
      list.index_map(branches, fn(branch, index) {
        tree_row(id, branch, branches, index, current, active, on_action)
      })
    }
  }
  glui.column(nodes) |> glui.id(id) |> glui.role("tree") |> table_layout()
}

fn collect_branches(
  nodes: List(TreeItem),
  expanded: fn(String) -> Bool,
  depth: Int,
  parent: Option(String),
  acc: List(Branch),
) -> List(Branch) {
  case nodes {
    [] -> acc
    [item, ..rest] -> {
      let open = item.children != [] && expanded(item.id)
      let acc = [Branch(item, depth, parent, open), ..acc]
      let acc = case open {
        True ->
          collect_branches(
            item.children,
            expanded,
            depth + 1,
            Some(item.id),
            acc,
          )
        False -> acc
      }
      collect_branches(rest, expanded, depth, parent, acc)
    }
  }
}

fn tree_row(
  id: String,
  branch: Branch,
  branches: List(Branch),
  index: Int,
  current: String,
  active: Option(String),
  on_action: fn(TreeAction) -> msg,
) -> glui.Node(msg) {
  let TreeItem(key, label, children) = branch.item
  let #(marker, activate) = case children, branch.open {
    [], _ -> #(glui.row([]) |> glui.style([s.w(4)]), ChooseNode(key))
    _, True -> #(c.icon("chevron_down", ""), SetExpanded(key, False))
    _, False -> #(c.icon("chevron_right", ""), SetExpanded(key, True))
  }
  let node =
    c.row([
      marker,
      c.text(label) |> glui.style([s.truncate(), s.min_w(0), s.shrink()]),
    ])
  let node = case children {
    [] -> node
    _ ->
      node
      |> glui.attr("a11y_expanded", case branch.open {
        True -> "true"
        False -> "false"
      })
      |> glui.on("expand", fn(_) { on_action(SetExpanded(key, True)) })
      |> glui.on("collapse", fn(_) { on_action(SetExpanded(key, False)) })
  }
  node
  |> glui.id(id <> "-item-" <> key)
  |> glui.role("treeitem")
  |> glui.label(label)
  |> glui.tab_index(case key == current {
    True -> 0
    False -> -1
  })
  |> glui.focus(active == Some(key))
  |> glui.selected(active == Some(key))
  |> glui.on("click", fn(_) { on_action(activate) })
  |> glui.listen("key_down", False, fn(key) {
    let action = tree_key(key, branch, branches, index)
    #(on_action(action), action != IgnoreTreeAction)
  })
  |> fixed_row(36)
  |> decorate_row(False)
  |> glui.style([
    s.gap(2),
    s.padding(0, 12, 0, 16 + branch.depth * 20),
    s.min_w(0),
    s.focus_visible([s.ring_inset_token(2, "focus_ring")]),
  ])
}

fn tree_key(
  key: String,
  branch: Branch,
  branches: List(Branch),
  index: Int,
) -> TreeAction {
  let item = branch.item
  case key, item.children, branch.open {
    "ArrowRight", [child, ..], True -> ChooseNode(child.id)
    "ArrowRight", [_, ..], False -> SetExpanded(item.id, True)
    "ArrowLeft", _, True -> SetExpanded(item.id, False)
    "ArrowLeft", _, False ->
      case branch.parent {
        Some(id) -> ChooseNode(id)
        None -> IgnoreTreeAction
      }
    "ArrowDown", _, _ -> choose_tree_at(branches, index + 1)
    "ArrowUp", _, _ -> choose_tree_at(branches, index - 1)
    "Home", _, _ -> choose_tree_at(branches, 0)
    "End", _, _ -> choose_tree_at(branches, list.length(branches) - 1)
    _, _, _ -> IgnoreTreeAction
  }
}

fn choose_tree_at(branches: List(Branch), index: Int) -> TreeAction {
  case index < 0 {
    True -> IgnoreTreeAction
    False ->
      case list.drop(branches, index) {
        [branch, ..] -> ChooseNode(branch.item.id)
        [] -> IgnoreTreeAction
      }
  }
}

fn parse_int(value: String) -> Int {
  case int.parse(value) {
    Ok(number) -> number
    Error(_) -> 0
  }
}

fn lane_count(columns: Int) -> Int {
  int.max(1, int.min(64, columns))
}

fn ceil_div(value: Int, divisor: Int) -> Int {
  case value <= 0 {
    True -> 0
    False -> 1 + { value - 1 } / divisor
  }
}

fn generate(first: Int, end: Int, build: fn(Int) -> a) -> List(a) {
  // Count down and prepend to produce display order without a second list.
  generate_into(first, end, build, [])
}

fn generate_into(
  first: Int,
  end: Int,
  build: fn(Int) -> a,
  acc: List(a),
) -> List(a) {
  case first >= end {
    True -> acc
    False -> generate_into(first, end - 1, build, [build(end - 1), ..acc])
  }
}
