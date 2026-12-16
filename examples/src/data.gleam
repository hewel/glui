import data/catalog
import gleam/dict.{type Dict}
import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/set.{type Set}
import glui
import glui/data as d
import glui/i18n
import glui/style as s
import glui/subscription
import glui_shadcn/button
import glui_shadcn/data_grid
import glui_shadcn/input
import glui_shadcn/layout
import glui_shadcn/pagination
import glui_shadcn/separator
import glui_shadcn/table
import glui_shadcn/theme
import glui_shadcn/tokens as t
import glui_shadcn/tree
import glui_shadcn/typography

pub const window = #("Glui · Data", 1040, 720)

const page_size = 8

pub type Mode {
  DataGrid
  Table
  VirtualList
  Tree
}

pub opaque type Model {
  Model(
    index: catalog.Index,
    height: Int,
    scroll: Int,
    mode: Mode,
    query: String,
    cursor: Int,
    sort: d.Sort,
    selected: Set(String),
    focused: Bool,
    widths: Dict(String, Int),
    drag: Option(#(String, Int)),
    resized: String,
    expanded: Set(String),
    current: Option(String),
  )
}

pub type Msg {
  Switch(Mode)
  Search(String)
  Resize(Int, Int)
  Grid(d.GridAction)
  Browse(d.BrowseAction)
  Page(Int)
  Branch(d.TreeAction)
  Clear
}

pub fn init() -> Model {
  Model(
    catalog.search(""),
    window.2,
    0,
    DataGrid,
    "",
    0,
    d.Sort("id", d.Ascending),
    set.new(),
    False,
    dict.from_list([
      #("id", 144),
      #("title", 280),
      #("district", 160),
      #("round", 120),
    ]),
    None,
    "",
    set.new(),
    None,
  )
}

pub fn subscriptions(_model: Model) -> subscription.Subscription(Msg) {
  subscription.resize(Resize)
}

fn viewport(model: Model) -> d.Viewport {
  let chrome = case model.mode {
    DataGrid -> 280
    _ -> 240
  }
  d.viewport(
    catalog.count(model.index),
    model.scroll,
    int.clamp(model.height - chrome, 160, 520),
    40,
  )
}

fn position(model: Model, rank: Int) -> Model {
  let windowed = d.reveal(viewport(model), rank)
  Model(..model, cursor: rank, scroll: d.offset(windowed), current: None)
}

fn toggle(model: Model, rank: Int) -> Model {
  case catalog.count(model.index) {
    0 -> model
    _ -> {
      let id = catalog.at(model.index, model.sort, rank).code
      let selected = case set.contains(model.selected, id) {
        True -> set.delete(model.selected, id)
        False -> set.insert(model.selected, id)
      }
      Model(..model, selected: selected, cursor: rank, focused: True)
    }
  }
}

fn width(model: Model, id: String) -> Int {
  let assert Ok(value) = dict.get(model.widths, id)
  value
}

fn resize(model: Model, id: String, value: Int) -> Model {
  Model(
    ..model,
    resized: id,
    widths: dict.insert(model.widths, id, int.clamp(value, 88, 480)),
  )
}

fn grid_action(model: Model, action: d.GridAction) -> Model {
  case action {
    d.Browse(action) -> update(model, Browse(action))
    d.Scroll(delta) ->
      Model(..model, scroll: d.offset(d.scroll(viewport(model), delta)))
    d.BodyBlur -> Model(..model, focused: False)
    d.ToggleAt(rank) -> toggle(model, rank)
    d.SortBy(id) ->
      Model(
        ..model,
        sort: d.next_sort(Some(model.sort), id),
        scroll: 0,
        cursor: 0,
        resized: "",
      )
    d.BeginResize(id) -> Model(..model, drag: Some(#(id, width(model, id))))
    d.DragResize(id, delta) ->
      case model.drag {
        Some(#(column, start)) if column == id ->
          resize(model, id, start + delta)
        _ -> model
      }
    d.StepResize(id, delta) -> resize(model, id, width(model, id) + delta)
    d.EndResize -> Model(..model, drag: None)
    d.IgnoreGridAction -> model
  }
}

pub fn update(model: Model, msg: Msg) -> Model {
  case msg {
    Switch(mode) ->
      position(
        Model(..model, mode: mode, focused: False, drag: None, resized: ""),
        model.cursor,
      )
    Search(query) ->
      Model(
        ..model,
        query: query,
        index: catalog.search(query),
        cursor: 0,
        scroll: 0,
        current: None,
        focused: False,
      )
    Resize(_, height) -> {
      let next = Model(..model, height: height)
      Model(..next, scroll: d.offset(viewport(next)))
    }
    Grid(action) -> grid_action(model, action)
    Browse(d.Move(step)) ->
      position(
        model,
        d.navigate(
          model.cursor,
          step,
          catalog.count(model.index),
          1,
          viewport(model),
        ),
      )
    Browse(d.ToggleCurrent) -> toggle(model, model.cursor)
    Browse(d.IgnoreKey) | Branch(d.IgnoreTreeAction) -> model
    Page(index) ->
      position(
        model,
        d.page(catalog.count(model.index), index, page_size).start,
      )
    Branch(d.ChooseNode(id)) -> Model(..model, current: Some(id))
    Branch(d.SetExpanded(id, open)) -> {
      let expanded = case open {
        True -> set.insert(model.expanded, id)
        False -> set.delete(model.expanded, id)
      }
      Model(..model, expanded: expanded, current: Some(id))
    }
    Clear -> Model(..model, selected: set.new())
  }
}

pub fn view(model: Model) -> glui.Node(Msg) {
  let windowed = viewport(model)
  layout.column([
    layout.row([
      typography.heading(1, "Data explorer") |> glui.style([s.text_px(24)]),
      typography.muted("100,000 sample surveys"),
      layout.spacer(),
      input.input_with(
        input.Config(
          ..input.config(
            "data-search",
            "Filter by survey title",
            model.query,
            Search,
          ),
          placeholder: "Filter by survey title",
        ),
        input.styles(),
      )
        |> glui.style([s.w_px(260), s.shrink()]),
    ])
      |> glui.style([s.gap(3), s.wrap()]),
    layout.row([
      choice("data-grid-view", "DataGrid", DataGrid, model.mode),
      choice("data-table-view", "Table", Table, model.mode),
      choice("data-list-view", "Virtual List", VirtualList, model.mode),
      choice("data-tree-view", "Tree", Tree, model.mode),
      layout.spacer(),
      typography.small(int.to_string(set.size(model.selected)) <> " selected"),
      button.ghost("Clear selection", Clear)
        |> glui.id("data-clear")
        |> glui.disabled(set.size(model.selected) == 0),
    ])
      |> glui.style([s.gap(1), s.wrap()]),
    separator.separator(),
    case model.mode {
      DataGrid -> grid(model, windowed)
      Table ->
        table.table(
          "data-table",
          "No matching surveys",
          columns(model),
          page_rows(model),
        )
      VirtualList -> continuous(model, windowed)
      Tree ->
        tree.tree_view(
          "data-tree",
          "No matching surveys",
          roots(page_rows(model)),
          set.contains(model.expanded, _),
          model.current,
          Branch,
        )
    },
    separator.separator(),
    footer(model, windowed),
    typography.muted(case model.mode {
      DataGrid ->
        "Click ID or Survey to sort. Drag a column divider to resize. Press Space to select a row."
      Table -> "Pages follow the grid sort order."
      VirtualList ->
        "Use the arrow keys to move and Space to select. Home and End jump to the first and last rows."
      Tree ->
        "This page groups surveys by district. Press Right to expand a district and Left to collapse it."
    }),
  ])
  |> glui.role("main")
  |> glui.style([
    s.w_percent(100),
    s.h_percent(100),
    s.scroll(),
    s.p(6),
    s.gap(3),
    t.bg(t.Background),
    t.text(t.Foreground),
    theme.light(),
  ])
  |> glui.style(theme.apply_palette(theme.neutral_light()))
}

fn choice(id, title, mode, current) {
  button.ghost(title, Switch(mode))
  |> glui.id(id)
  |> glui.role("button")
  |> glui.selected(mode == current)
  |> glui.style([s.selected([t.bg(t.Secondary), s.weight(600)])])
}

fn cell(value: String) -> glui.Node(Msg) {
  typography.text(value)
  |> glui.style([s.px(3), s.truncate(), s.tabular_nums()])
}

fn columns(model: Model) -> List(d.Column(catalog.Record, Msg)) {
  [
    d.Column("id", "ID", width(model, "id"), fn(record: catalog.Record) {
      cell(record.code)
    }),
    d.Column(
      "title",
      "Survey",
      width(model, "title"),
      fn(record: catalog.Record) { cell(record.title) },
    ),
    d.Column(
      "district",
      "District",
      width(model, "district"),
      fn(record: catalog.Record) { cell(record.district) },
    ),
    d.Column(
      "round",
      "Round",
      width(model, "round"),
      fn(record: catalog.Record) { cell(int.to_string(record.round)) },
    ),
  ]
}

fn row(model: Model, rank: Int) -> d.Row(catalog.Record) {
  let record = catalog.at(model.index, model.sort, rank)
  d.Row(record.code, record)
}

fn grid(model: Model, windowed: d.Viewport) -> glui.Node(Msg) {
  data_grid.data_grid(d.Grid(
    id: "data-grid",
    empty: "No matching surveys",
    window: windowed,
    columns: columns(model),
    sortable: ["id", "title"],
    sort: Some(model.sort),
    cursor: model.cursor,
    focus: model.focused,
    load: fn(rank) {
      let item = row(model, rank)
      d.GridRow(item, set.contains(model.selected, item.id))
    },
    on_action: Grid,
  ))
  |> glui.label("Survey records")
}

fn continuous(model: Model, windowed: d.Viewport) -> glui.Node(Msg) {
  case catalog.count(model.index) {
    0 -> typography.muted("No matching surveys")
    _ ->
      d.virtual_list(
        "data-list",
        windowed,
        fn(rank) {
          let record = catalog.at(model.index, model.sort, rank)
          layout.row([
            cell(record.code),
            cell(record.title),
            layout.spacer(),
            cell(record.district),
          ])
          |> glui.id("data-list-row-" <> record.code)
          |> glui.role("listitem")
          |> glui.tab_index(-1)
          |> glui.selected(set.contains(model.selected, record.code))
          |> glui.on("click", fn(_) { Grid(d.ToggleAt(rank)) })
          |> glui.style([
            s.hover([t.bg(t.Secondary)]),
            s.selected([t.bg(t.SelectedSurface)]),
            ..case model.cursor == rank {
              True -> [s.border_left_token(3, t.color_token(t.Primary))]
              False -> []
            }
          ])
        },
        fn(delta) { Grid(d.Scroll(delta)) },
      )
      |> glui.label("Survey list")
      |> glui.focus(model.focused)
      |> glui.on("blur", fn(_) { Grid(d.BodyBlur) })
      |> d.on_browse(Browse)
  }
}

fn page(model: Model) -> d.Page {
  d.page(catalog.count(model.index), model.cursor / page_size, page_size)
}

fn page_rows(model: Model) -> List(d.Row(catalog.Record)) {
  d.page_items(page(model), row(model, _))
}

fn roots(rows: List(d.Row(catalog.Record))) -> List(d.TreeItem) {
  list.filter_map(["North", "East", "South", "West"], fn(name) {
    let children =
      rows
      |> list.filter_map(fn(item) {
        case item.value.district == name {
          True ->
            Ok(d.TreeItem(item.id, item.id <> " · " <> item.value.title, []))
          False -> Error(Nil)
        }
      })
    case children {
      [] -> Error(Nil)
      _ -> Ok(d.TreeItem(name, name, children))
    }
  })
}

fn stats(start: Int, end: Int, total: Int) -> String {
  case total {
    0 -> "0 rows"
    _ -> {
      let locale = i18n.en()
      "Rows "
      <> i18n.format_int(locale, start + 1)
      <> "–"
      <> i18n.format_int(locale, end)
      <> " of "
      <> i18n.format_int(locale, total)
    }
  }
}

fn footer(model: Model, windowed: d.Viewport) -> glui.Node(Msg) {
  let children = case model.mode {
    Table | Tree -> {
      let p = page(model)
      let locale = i18n.en()
      [
        typography.small(stats(p.start, p.end, p.total)),
        pagination.pagination(
          "data-page",
          locale,
          pagination.PaginationLabels(
            "Pages",
            "First",
            "Previous",
            "Next",
            "Last",
          ),
          p,
          Page,
        ),
      ]
    }
    _ -> {
      let #(first, last) = d.visible(windowed)
      let summary = case model.resized {
        "" -> {
          let title = case model.sort.column {
            "id" -> "ID"
            _ -> "Survey"
          }
          title
          <> case model.sort.direction {
            d.Ascending -> " ascending"
            d.Descending -> " descending"
          }
        }
        id -> "Column width: " <> int.to_string(width(model, id)) <> " px"
      }
      [
        typography.small(stats(first, last, catalog.count(model.index))),
        typography.muted(summary),
      ]
    }
  }
  layout.row(children)
  |> glui.style([s.between(), s.wrap(), s.tabular_nums(), s.min_h(10)])
}
