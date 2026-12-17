import gleam/int
import gleam/list
import gleam/option.{Some}
import glui
import glui/assets
import glui/data.{
  type Column, type Grid, type GridAction, type GridRow, Ascending, BeginResize,
  BodyBlur, Browse, Descending, DragResize, EndResize, GridRow, IgnoreGridAction,
  Scroll, Sort, SortBy, StepResize, ToggleAt,
}
import glui/gestures
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/table
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    root: List(Style),
    header: List(Style),
    sort_button: List(Style),
    resize: List(Style),
    body: List(Style),
    row: List(Style),
    cell: List(Style),
    selection: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [], [], [], [])
}

/// Render an interactive table with sticky headers, sortable controls,
/// keyboard and pointer resize handles, and independently selected rows.
pub fn data_grid(grid: Grid(row, msg)) -> glui.Node(msg) {
  data_grid_with(grid, styles())
}

pub fn data_grid_with(grid: Grid(row, msg), styles: Styles) -> glui.Node(msg) {
  let send = grid.on_action
  let header =
    table.header([
      selection_gutter(),
      ..list.map(grid.columns, grid_header(grid, _, styles))
    ])
    |> glui.style(styles.header)
  let body =
    data.virtual_rows(
      grid.id <> "-rows",
      grid.window,
      grid.load,
      fn(item) { item.row.id },
      fn(index, item) { grid_row(grid, index, item, styles) },
      fn() { table.empty_rows(grid.empty) },
      fn(delta) { send(Scroll(delta)) },
    )
    |> glui.role("rowgroup")
    |> glui.focus(grid.focus)
    |> glui.on("blur", fn(_) { send(BodyBlur) })
    |> data.on_browse(fn(action) { send(Browse(action)) })
    |> glui.style(styles.body)
  glui.column([header, body])
  |> glui.id(grid.id)
  |> glui.role("grid")
  |> glui.style([
    s.w_percent(100),
    s.stretch(),
    s.start(),
    s.min_w(0),
    s.clip(),
    ..styles.root
  ])
}

fn grid_header(
  grid: Grid(row, msg),
  column: Column(row, msg),
  styles: Styles,
) -> glui.Node(msg) {
  let send = grid.on_action
  let key = column.id
  let #(sort_attr, indicator) = case grid.sort {
    Some(Sort(id, direction)) if id == column.id -> {
      let #(sort_attr, glyph) = case direction {
        Ascending -> #("ascending", assets.ChevronUp)
        Descending -> #("descending", assets.ChevronDown)
      }
      #(sort_attr, [
        assets.icon(glyph, "")
        |> glui.style([s.w(4), s.h(4), t.text(t.Primary)]),
      ])
    }
    _ -> #("none", [])
  }
  let title = case list.contains(grid.sortable, column.id) {
    True ->
      glui.row([table.header_text(column.title), ..indicator])
      |> glui.id(grid.id <> "-sort-" <> column.id)
      |> glui.label(column.title)
      |> glui.a11y_sort(sort_attr)
      |> glui.role("button")
      |> glui.tab_index(0)
      |> glui.on("click", fn(_) { send(SortBy(key)) })
      |> glui.style([
        s.items_center(),
        s.start(),
        s.gap(1),
        s.h(10),
        s.hover([t.bg(t.Accent)]),
        s.active([t.bg(t.ControlPressed)]),
        control.feedback(),
        s.focus_visible([s.ring_inset_token(2, t.color_token(t.Ring))]),
        s.clip(),
        ..styles.sort_button
      ])
    False -> table.header_text(column.title)
  }
  glui.row([
    title |> glui.style([s.grow(), s.shrink(), s.min_w(0)]),
    resize_handle(grid.id <> "-resize-" <> key, column, send, styles.resize),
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
  field: Column(row, msg),
  send: fn(GridAction) -> msg,
  overrides: List(Style),
) -> glui.Node(msg) {
  let column = field.id
  glui.row([
    glui.column([]) |> glui.style([s.w_px(1), s.h(5), t.bg(t.Border)]),
  ])
  |> glui.id(id)
  |> glui.attr("cursor", "col-resize")
  |> glui.role("separator")
  |> glui.label(field.title)
  |> glui.attr("a11y_value", int.to_string(int.max(1, field.width)))
  // Columns occupy at least one pixel; native pixel widths end at 32767.
  |> glui.attr("a11y_min", "1")
  |> glui.attr("a11y_max", "32767")
  |> glui.tab_index(0)
  |> glui.on("pointer_down", fn(_) { send(BeginResize(column)) })
  |> glui.on("pointer_up", fn(_) { send(EndResize) })
  |> glui.on("pointer_cancel", fn(_) { send(EndResize) })
  |> glui.listen("drag", False, fn(raw) {
    case gestures.decode_drag(raw) {
      Ok(sample) -> #(send(DragResize(column, sample.delta.x)), True)
      Error(_) -> #(send(IgnoreGridAction), False)
    }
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
    t.rounded(t.RadiusSm),
    t.corners(),
    s.hover([t.bg(t.Accent)]),
    s.active([t.bg(t.ControlPressed)]),
    s.focus_visible([s.ring_inset_token(2, t.color_token(t.Ring))]),
    ..overrides
  ])
}

fn grid_row(
  grid: Grid(row, msg),
  index: Int,
  item: GridRow(row),
  styles: Styles,
) -> glui.Node(msg) {
  let GridRow(row, selected) = item
  let send = grid.on_action
  let toggle =
    glui.row(case selected {
      True -> [assets.icon(assets.Check, "") |> glui.style([s.w(4), s.h(4)])]
      False -> []
    })
    |> glui.style([
      s.w_px(18),
      s.h_px(18),
      s.rounded_px(5),
      t.corners(),
      s.center(),
      s.items_center(),
      t.border(t.BorderStrong),
      s.checked([t.bg(t.Primary), t.text(t.PrimaryForeground)]),
      ..styles.selection
    ])
    |> glui.checked(selected)
  let cursor = grid.cursor == index
  let gutter =
    glui.row([toggle])
    |> glui.role("gridcell")
    |> gutter_style()
    |> glui.style(case cursor {
      True -> [s.inner_border_left_token(3, t.color_token(t.Primary))]
      False -> []
    })
  let cells =
    list.map(grid.columns, fn(column) {
      table.cell_box(column.width, column.cell(row.value))
      |> glui.role("gridcell")
      |> glui.style(styles.cell)
    })
  table.data_row([gutter, ..cells], cursor)
  |> glui.id(grid.id <> "-row-" <> row.id)
  |> glui.selected(selected)
  |> glui.tab_index(-1)
  |> glui.on("click", fn(_) { send(ToggleAt(index)) })
  |> glui.style(styles.row)
}

fn gutter_style(node: glui.Node(msg)) -> glui.Node(msg) {
  node |> glui.style([s.w(12), s.h_percent(100), s.center(), s.items_center()])
}

fn selection_gutter() -> glui.Node(msg) {
  glui.row([])
  |> glui.role("columnheader")
  |> gutter_style()
}
