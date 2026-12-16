import gleam/dict.{type Dict}
import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/set.{type Set}
import glui
import glui/assets
import glui/data
import glui/i18n
import glui/style as s
import glui/subscription
import glui_shadcn/badge
import glui_shadcn/button
import glui_shadcn/data_grid
import glui_shadcn/layout
import glui_shadcn/pagination
import glui_shadcn/separator
import glui_shadcn/table
import glui_shadcn/tokens as t
import glui_shadcn/tree
import glui_shadcn/typography

import grid/catalog.{type Record}
import lui_theme

pub const window = #("组件库 · 城市档案", 1032, 724)

const table_size = 6

/// Available presentations of the catalog.
pub type Mode {
  DataGrid
  Table
  List
  Cards
  Tree
}

type Field {
  Number
  Title
  Batch
  Review
}

/// Catalog position, selection and presentation state.
pub opaque type Model {
  Model(
    mode: Mode,
    width: Int,
    height: Int,
    scroll: Int,
    table_page: Int,
    cursor: Int,
    sort: Option(data.Sort),
    selected: Set(Int),
    focus_rows: Bool,
    widths: Dict(String, Int),
    drag_width: Option(#(String, Int)),
    size_hint: Option(Field),
    expanded: Set(String),
    tree_item: Option(String),
  )
}

/// Intents delivered by the catalog's controls and window subscription.
pub type Msg {
  Switch(Mode)
  WindowSize(Int, Int)
  GridEvent(data.GridAction)
  Browse(data.BrowseAction)
  Scroll(Int)
  ToggleRow(Int)
  BlurRows
  ClearSelection
  OpenPage(Int)
  TreeEvent(data.TreeAction)
}

/// Open the catalog at the first record without materializing a source list.
pub fn init() -> Model {
  Model(
    DataGrid,
    window.1,
    window.2,
    0,
    0,
    0,
    Some(data.Sort("number", data.Ascending)),
    set.new(),
    False,
    dict.new(),
    None,
    None,
    set.new(),
    None,
  )
}

/// Recompute the bounded viewport when logical window dimensions change.
pub fn subscriptions(_model: Model) -> subscription.Subscription(Msg) {
  subscription.resize(WindowSize)
}

/// Apply browsing, selection, sort, tree and resize intents.
pub fn update(model: Model, message: Msg) -> Model {
  case message {
    Switch(mode) if mode != model.mode ->
      position(
        Model(
          ..model,
          mode: mode,
          focus_rows: False,
          size_hint: None,
          drag_width: None,
        ),
        model.cursor,
      )
    Switch(_) -> model
    WindowSize(width, height) ->
      position(Model(..model, width: width, height: height), model.cursor)
    GridEvent(action) -> grid_action(model, action)
    Browse(action) -> browse(model, action)
    Scroll(delta) -> scroll_view(model, delta)
    ToggleRow(index) -> toggle_row(model, index)
    BlurRows -> Model(..model, focus_rows: False)
    ClearSelection -> Model(..model, selected: set.new(), size_hint: None)
    OpenPage(index) ->
      position(model, data.page(catalog.total, index, table_size).start)
    TreeEvent(action) -> tree_action(model, action)
  }
}

fn browse(model: Model, action: data.BrowseAction) -> Model {
  case action {
    data.Move(step) ->
      position(
        model,
        data.navigate(
          model.cursor,
          step,
          catalog.total,
          lanes(model),
          viewport(model),
        ),
      )
    data.ToggleCurrent -> toggle_row(model, model.cursor)
    data.IgnoreKey -> model
  }
}

fn position(model: Model, rank: Int) -> Model {
  let windowed = data.reveal(viewport(model), rank / lanes(model))
  Model(
    ..model,
    cursor: rank,
    scroll: data.offset(windowed),
    table_page: rank / table_size,
  )
}

fn scroll_view(model: Model, delta: Int) -> Model {
  let windowed = data.scroll(viewport(model), delta)
  Model(..model, scroll: data.offset(windowed))
}

fn toggle_row(model: Model, rank: Int) -> Model {
  let index = catalog.index_at(rank, model.sort)
  let selected = case set.contains(model.selected, index) {
    True -> set.delete(model.selected, index)
    False -> set.insert(model.selected, index)
  }
  Model(..model, selected: selected, cursor: rank, focus_rows: True)
}

fn grid_action(model: Model, action: data.GridAction) -> Model {
  case action {
    data.Browse(action) -> browse(model, action)
    data.BodyBlur -> Model(..model, focus_rows: False)
    data.Scroll(delta) -> scroll_view(model, delta)
    data.ToggleAt(index) -> toggle_row(model, index)
    data.SortBy(id) ->
      Model(
        ..model,
        sort: Some(data.next_sort(model.sort, id)),
        cursor: 0,
        scroll: 0,
        table_page: 0,
        size_hint: None,
      )
    data.BeginResize(id) ->
      case field_for(id) {
        Some(field) ->
          Model(
            ..model,
            drag_width: Some(#(id, column_width(model, field))),
            size_hint: Some(field),
          )
        None -> model
      }
    data.DragResize(id, delta) ->
      case model.drag_width, field_for(id) {
        Some(#(column, start)), Some(field) if column == id ->
          resize_column(model, field, start + delta)
        _, _ -> model
      }
    data.StepResize(id, delta) ->
      case field_for(id) {
        Some(field) ->
          resize_column(model, field, column_width(model, field) + delta)
        None -> model
      }
    data.EndResize -> Model(..model, drag_width: None)
    data.IgnoreGridAction -> model
  }
}

fn resize_column(model: Model, field: Field, desired: Int) -> Model {
  let width = int.max(88, int.min(480, desired))
  Model(
    ..model,
    widths: dict.insert(model.widths, field_id(field), width),
    size_hint: Some(field),
  )
}

fn tree_action(model: Model, action: data.TreeAction) -> Model {
  case action {
    data.ChooseNode(id) -> Model(..model, tree_item: Some(id))
    data.SetExpanded(id, open) -> {
      let expanded = case open {
        True -> set.insert(model.expanded, id)
        False -> set.delete(model.expanded, id)
      }
      Model(..model, expanded: expanded, tree_item: Some(id))
    }
    data.IgnoreTreeAction -> model
  }
}

fn lanes(model: Model) -> Int {
  case model.mode, model.width {
    Cards, width if width < 480 -> 1
    Cards, width if width < 760 -> 2
    Cards, _ -> 3
    _, _ -> 1
  }
}

fn viewport(model: Model) -> data.Viewport {
  let lanes = lanes(model)
  let row_height = case model.mode {
    Cards -> 112
    _ -> 40
  }
  // The surrounding header, tabs, toolbar and keyboard help occupy the rest
  // of the window. At smaller sizes, allow the shell itself to scroll.
  let chrome = case model.width < 620 {
    True -> 410
    False -> 360
  }
  let height = int.max(160, model.height - chrome)
  data.viewport(
    data.grid_rows(catalog.total, lanes),
    model.scroll,
    height,
    row_height,
  )
}

/// Present the same indexed archive as a grid, table, list, cards or tree.
pub fn view(model: Model) -> glui.Node(Msg) {
  let windowed = viewport(model)
  layout.column([
    masthead(),
    mode_bar(model.mode),
    layout.column([
      toolbar(model),
      separator.separator(),
      content(model, windowed),
      separator.separator(),
      footer(model, windowed),
    ])
      |> glui.style([
        s.w_percent(100),
        s.min_w(0),
        s.clip(),
        s.gap(0),
        s.rounded_px(10),
        s.corners_continuous(),
        s.border_px_token(1, "border_subtle"),
        s.shadow_sm(),
        s.bg_token("panel"),
      ]),
    hint(model.mode),
  ])
  |> glui.role("main")
  |> glui.style([
    s.w_percent(100),
    s.h_percent(100),
    s.scroll(),
    s.px(8),
    s.py(6),
    s.gap(4),
    s.bg_token("surface"),
    s.text_token("text"),
    s.at_max_width(620, [s.px(4), s.py(4), s.gap(3)]),
  ])
  |> lui_theme.dark()
}

fn masthead() -> glui.Node(Msg) {
  row([
    layout.column([
      typography.heading(1, "城市档案") |> glui.style([s.text_px(24)]),
      muted("浏览档案编号、入库批次与复核状态。"),
    ])
      |> glui.style([s.gap(1)]),
    badge.badge_with(badge.Secondary, "示例数据 · 100,000 条", badge.styles())
      |> glui.style([s.tabular_nums()]),
  ])
  |> glui.style([s.w_percent(100), s.between(), s.wrap(), s.gap(2)])
}

fn mode_bar(current: Mode) -> glui.Node(Msg) {
  group("档案视图", [
    mode_button("data-grid", "数据网格", DataGrid, current),
    mode_button("table", "分页表格", Table, current),
    mode_button("list", "连续列表", List, current),
    mode_button("cards", "卡片网格", Cards, current),
    mode_button("tree", "分类目录", Tree, current),
  ])
  |> glui.style([
    t.gap(t.Space1),
    t.padding(t.Space1),
    t.bg(t.Sunken),
    t.rounded(t.RadiusMd),
    t.border(t.BorderSubtle),
  ])
}

fn mode_button(
  id: String,
  title: String,
  mode: Mode,
  current: Mode,
) -> glui.Node(Msg) {
  action_button("archive-mode-" <> id, title, button.Ghost, False, Switch(mode))
  |> glui.selected(mode == current)
  |> glui.style([
    s.grow(),
    s.selected([t.bg(t.Card), t.text(t.Foreground), s.weight(600)]),
  ])
}

fn toolbar(model: Model) -> glui.Node(Msg) {
  let count = set.size(model.selected)
  let summary = case model.mode {
    Tree -> "按档案主题归类"
    _ ->
      case model.size_hint {
        Some(field) ->
          field_title(field)
          <> "首选列宽 "
          <> int.to_string(column_width(model, field))
          <> " px"
        None -> sort_label(model.sort)
      }
  }
  row([
    row([
      typography.heading(2, case model.mode {
        Tree -> "档案分类"
        _ -> "档案记录"
      })
        |> glui.style([s.text_px(18)]),
      muted(summary),
    ])
      |> glui.style([s.wrap(), s.gap(3)]),
    row([
      typography.small("已选 " <> int.to_string(count) <> " 条")
        |> glui.style([s.tabular_nums()]),
      action_button(
        "archive-clear",
        "清空选择",
        button.Ghost,
        count == 0,
        ClearSelection,
      ),
    ])
      |> glui.style([s.gap(2)]),
  ])
  |> glui.style([
    s.w_percent(100),
    s.between(),
    s.wrap(),
    s.padding(6, 12, 6, 16),
    s.gap(1),
  ])
}

fn content(model: Model, windowed: data.Viewport) -> glui.Node(Msg) {
  case model.mode {
    DataGrid ->
      data_grid.data_grid(data.Grid(
        id: "archive-grid",
        empty: "没有记录",
        window: windowed,
        columns: columns(model),
        sortable: ["number", "batch"],
        sort: model.sort,
        cursor: model.cursor,
        focus: model.focus_rows,
        load: fn(rank) {
          let record = catalog.at(rank, model.sort)
          data.GridRow(
            data.Row(record.code, record),
            set.contains(model.selected, record.index),
          )
        },
        on_action: GridEvent,
      ))
      |> glui.label("档案数据网格")
    Table -> {
      let page = data.page(catalog.total, model.table_page, table_size)
      let rows =
        data.page_items(page, fn(rank) {
          let record = catalog.at(rank, model.sort)
          data.Row(record.code, record)
        })
      table.table("archive-table", "没有记录", columns(model), rows)
      |> glui.label("档案分页表格")
    }
    List ->
      data.virtual_list(
        "archive-list",
        windowed,
        virtual_item(model, _, False),
        Scroll,
      )
      |> browse_view(model, "档案连续列表")
    Cards ->
      data.virtual_grid(
        "archive-cards",
        windowed,
        catalog.total,
        lanes(model),
        virtual_item(model, _, True),
        Scroll,
      )
      |> browse_view(model, "档案卡片网格")
    Tree ->
      tree.tree_view(
        "archive-tree",
        "没有目录",
        tree_roots(),
        set.contains(model.expanded, _),
        model.tree_item,
        TreeEvent,
      )
      |> glui.label("档案分类目录")
  }
}

fn browse_view(
  node: glui.Node(Msg),
  model: Model,
  label: String,
) -> glui.Node(Msg) {
  node
  |> glui.label(label)
  |> glui.focus(model.focus_rows)
  |> glui.on("blur", fn(_) { BlurRows })
  |> data.on_browse(Browse)
}

fn columns(model: Model) -> List(data.Column(Record, Msg)) {
  list.map([Number, Title, Batch, Review], fn(field) {
    data.Column(
      field_id(field),
      field_title(field),
      column_width(model, field),
      field_cell(field, _),
    )
  })
}

fn field_id(field: Field) -> String {
  case field {
    Number -> "number"
    Title -> "title"
    Batch -> "batch"
    Review -> "review"
  }
}

fn field_for(id: String) -> Option(Field) {
  case id {
    "number" -> Some(Number)
    "title" -> Some(Title)
    "batch" -> Some(Batch)
    "review" -> Some(Review)
    _ -> None
  }
}

fn field_title(field: Field) -> String {
  case field {
    Number -> "编号"
    Title -> "档案名称"
    Batch -> "入库批次"
    Review -> "复核状态"
  }
}

fn column_width(model: Model, field: Field) -> Int {
  case dict.get(model.widths, field_id(field)) {
    Ok(width) -> width
    Error(_) ->
      case field {
        Number -> 144
        Title -> 260
        Batch -> 136
        Review -> 136
      }
  }
}

fn field_cell(field: Field, record: Record) -> glui.Node(Msg) {
  let node = case field {
    Number -> typography.small(record.code) |> glui.style([s.tabular_nums()])
    Title -> typography.text(record.title)
    Batch -> muted(record.batch)
    Review -> review_badge(record.reviewed)
  }
  case field {
    Review -> node |> glui.style([s.margin_sides(0, 0, 0, 12)])
    _ -> node |> glui.style([s.px(3)])
  }
}

fn review_badge(reviewed: Bool) -> glui.Node(msg) {
  case reviewed {
    True -> badge.badge_with(badge.Success, "已复核", badge.styles())
    False -> badge.badge_with(badge.Warning, "待复核", badge.styles())
  }
}

fn virtual_item(model: Model, rank: Int, card: Bool) -> glui.Node(Msg) {
  let record = catalog.at(rank, model.sort)
  let selected = set.contains(model.selected, record.index)
  let modifier = case card {
    True -> "cards"
    False -> "list"
  }
  let detail =
    row([muted(record.batch), review_badge(record.reviewed)])
    |> glui.style([s.gap(2), s.items_center()])
  let heading =
    row([
      cursor_mark(model.cursor == rank),
      marker(selected),
      typography.small(record.code) |> glui.style([s.tabular_nums()]),
    ])
    |> glui.style([s.gap(2)])
  let node = case card {
    True ->
      layout.column([heading, typography.text(record.title), detail])
      |> glui.style([
        s.margin(2),
        s.p(3),
        s.gap(1),
        s.rounded_px(8),
        s.border_px_token(1, "border_subtle"),
      ])
    False ->
      row([
        heading |> glui.style([s.w(38)]),
        typography.text(record.title)
          |> glui.style([s.grow(), s.shrink(), s.min_w(0), s.truncate()]),
        detail,
      ])
      |> glui.style([s.px(4), s.gap(3)])
  }
  node
  |> glui.id("archive-" <> modifier <> "-row-" <> record.code)
  |> glui.role("listitem")
  |> glui.tab_index(-1)
  |> glui.selected(selected)
  |> glui.on("click", fn(_) { ToggleRow(rank) })
  |> glui.style([
    s.clip(),
    s.min_w(0),
    s.bg_token("panel"),
    s.hover([s.bg_token("hover")]),
    s.selected([s.bg_token("selected_surface")]),
  ])
}

fn cursor_mark(current: Bool) -> glui.Node(msg) {
  glui.row([])
  |> glui.style([
    s.w_px(2),
    s.h(4),
    ..case current {
      True -> [s.bg_token("accent")]
      False -> []
    }
  ])
}

fn marker(selected: Bool) -> glui.Node(msg) {
  glui.row(case selected {
    True -> [assets.icon(assets.Check, "") |> glui.style([s.w(4), s.h(4)])]
    False -> []
  })
  |> glui.checked(selected)
  |> glui.style([
    s.w(5),
    s.h(5),
    s.center(),
    s.items_center(),
    s.rounded_px(5),
    s.border_px_token(1, "border_strong"),
    s.checked([s.bg_token("accent"), s.text_token("on_accent")]),
  ])
}

fn footer(model: Model, windowed: data.Viewport) -> glui.Node(Msg) {
  let #(summary, commands) = case model.mode {
    Table -> {
      let page = data.page(catalog.total, model.table_page, table_size)
      let assert Ok(locale) = i18n.parse("zh-Hans")
      let labels = pagination.PaginationLabels("分页", "首页", "上一页", "下一页", "末页")
      #(
        range_label(page.start, page.end),
        pagination.pagination("archive-page", locale, labels, page, OpenPage),
      )
    }
    Tree -> #(
      case model.tree_item {
        None -> "展开目录以浏览子类"
        Some(_) -> "方向键可在可见目录项之间移动"
      },
      glui.row([]),
    )
    _ -> {
      let #(first, last) = data.visible(windowed)
      let lanes = lanes(model)
      let commands =
        group("定位档案", [
          action_button(
            "archive-first",
            "首条",
            button.Ghost,
            model.cursor == 0 && data.offset(windowed) == 0,
            Browse(data.Move(data.First)),
          ),
          action_button(
            "archive-last",
            "末条",
            button.Ghost,
            model.cursor == catalog.total - 1,
            Browse(data.Move(data.Last)),
          ),
        ])
      #(
        range_label(first * lanes, int.min(last * lanes, catalog.total)),
        commands,
      )
    }
  }
  row([muted(summary), commands])
  |> glui.style([
    s.w_percent(100),
    s.wrap(),
    s.between(),
    s.padding(4, 12, 4, 16),
    s.gap(2),
    s.min_h(12),
  ])
}

fn range_label(first: Int, last: Int) -> String {
  "显示第 "
  <> int.to_string(first + 1)
  <> "–"
  <> int.to_string(last)
  <> " 条 / 100,000"
}

fn sort_label(sort: Option(data.Sort)) -> String {
  case sort {
    Some(data.Sort(id, direction)) -> {
      let name = case field_for(id) {
        Some(field) -> field_title(field)
        None -> "编号"
      }
      name
      <> case direction {
        data.Ascending -> "升序"
        data.Descending -> "降序"
      }
    }
    None -> "按编号排列"
  }
}

fn hint(mode: Mode) -> glui.Node(msg) {
  muted(case mode {
    DataGrid -> "滚动或方向键浏览 · 空格键逐条选择 · 点击表头排序，拖动分隔线调整列宽"
    Table -> "使用分页控件查看其余档案。表格沿用数据网格的排序。"
    List | Cards -> "滚动、方向键或翻页键浏览 · 点击记录或按空格键逐条选择"
    Tree -> "右方向键展开目录或进入子类，左方向键折叠目录或返回上一级。"
  })
}

fn muted(value: String) -> glui.Node(msg) {
  typography.muted(value) |> glui.style([s.tabular_nums()])
}

fn tree_roots() -> List(data.TreeItem) {
  [
    data.TreeItem("water", "水系与岸线", [
      data.TreeItem("survey", "河岸普查卷宗", []),
      data.TreeItem("maps", "岸线测绘图", []),
    ]),
    data.TreeItem("buildings", "建筑与街区", [
      data.TreeItem("plans", "街区建筑图纸", []),
      data.TreeItem("works", "市政工程日志", []),
    ]),
    data.TreeItem("public", "公共空间", [
      data.TreeItem("facilities", "公共设施登记册", []),
      data.TreeItem("gardens", "园林养护记录", []),
    ]),
  ]
}

fn row(children) {
  layout.row(children)
  |> glui.style([t.gap(t.Space3), s.items_center(), s.start()])
}

fn group(label, children) {
  row(children)
  |> glui.role("group")
  |> glui.label(label)
  |> glui.style([t.gap(t.Space2), s.wrap()])
}

fn action_button(id, text, variant, disabled, msg) {
  button.button_with(
    button.Config(id, variant, button.DefaultSize(t.Sm), disabled, msg, [
      glui.text(text),
    ]),
    button.styles(),
  )
}
