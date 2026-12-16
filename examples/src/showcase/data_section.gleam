import gleam/dict
import gleam/int
import gleam/option.{type Option, None, Some}
import gleam/set
import glui
import glui/color
import glui/data
import glui/i18n
import glui/style as s
import glui_shadcn/data_grid
import glui_shadcn/layout.{column, row}
import glui_shadcn/pagination
import glui_shadcn/table
import glui_shadcn/tokens as t
import glui_shadcn/tree
import glui_shadcn/typography.{heading, muted, text}

pub type Model {
  Model(
    sort: data.Sort,
    widths: dict.Dict(String, Int),
    drag: Option(Int),
    selected: set.Set(Int),
    cursor: Int,
    focus: Bool,
    offset: Int,
    expanded: set.Set(String),
    active: Option(String),
    page: Int,
  )
}

pub fn init() {
  Model(
    data.Sort("hex", data.Ascending),
    dict.new(),
    None,
    set.new(),
    0,
    False,
    0,
    set.new(),
    Some("colors"),
    0,
  )
}

pub type Msg {
  Grid(data.GridAction)
  Tree(data.TreeAction)
  Page(Int)
}

// Each rank is a three-digit base-16 color. Permute the leading digit
// to sort by channel without materializing any off-screen rows.
const total = 4096

fn index(sort: data.Sort, rank: Int) {
  let n = case sort.direction {
    data.Ascending -> rank
    data.Descending -> total - 1 - rank
  }
  let high = n / 256
  let mid = n / 16 % 16
  let low = n % 16
  case sort.column {
    "green" -> mid * 256 + high * 16 + low
    "blue" -> mid * 256 + low * 16 + high
    _ -> n
  }
}

fn window(m: Model) {
  data.viewport(total, m.offset, 200, 40)
}

fn width(m: Model, id: String) {
  case dict.get(m.widths, id) {
    Ok(w) -> w
    Error(_) if id == "hex" -> 176
    Error(_) -> 112
  }
}

fn resize(m: Model, id: String, px: Int) {
  Model(..m, widths: dict.insert(m.widths, id, int.clamp(px, 88, 240)))
}

fn select(m: Model, rank: Int) {
  let id = index(m.sort, rank)
  let selected = case set.contains(m.selected, id) {
    True -> set.delete(m.selected, id)
    False -> set.insert(m.selected, id)
  }
  Model(..m, selected:, cursor: rank, focus: True)
}

pub fn update(m: Model, msg: Msg) {
  case msg {
    Page(page) -> Model(..m, page:)
    Tree(data.ChooseNode(id)) -> Model(..m, active: Some(id))
    Tree(data.SetExpanded(id, open)) -> {
      let expanded = case open {
        True -> set.insert(m.expanded, id)
        False -> set.delete(m.expanded, id)
      }
      Model(..m, expanded:, active: Some(id))
    }
    Grid(data.SortBy(id)) ->
      Model(
        ..m,
        sort: data.next_sort(Some(m.sort), id),
        cursor: 0,
        offset: 0,
        focus: False,
      )
    Grid(data.BeginResize(id)) -> Model(..m, drag: Some(width(m, id)))
    Grid(data.DragResize(id, delta)) ->
      case m.drag {
        Some(start) -> resize(m, id, start + delta)
        None -> m
      }
    Grid(data.StepResize(id, delta)) -> resize(m, id, width(m, id) + delta)
    Grid(data.EndResize) -> Model(..m, drag: None)
    Grid(data.Scroll(delta)) ->
      Model(..m, offset: data.offset(data.scroll(window(m), delta)))
    Grid(data.Browse(data.Move(step))) -> {
      let cursor = data.navigate(m.cursor, step, total, 1, window(m))
      Model(
        ..m,
        cursor:,
        focus: True,
        offset: data.offset(data.reveal(window(m), cursor)),
      )
    }
    Grid(data.Browse(data.ToggleCurrent)) -> select(m, m.cursor)
    Grid(data.ToggleAt(rank)) -> select(m, rank)
    Grid(data.BodyBlur) -> Model(..m, focus: False)
    Grid(data.IgnoreGridAction)
    | Grid(data.Browse(data.IgnoreKey))
    | Tree(data.IgnoreTreeAction) -> m
  }
}

fn sample(n: Int) {
  let r = n / 256 * 17
  let g = n / 16 % 16 * 17
  let b = n % 16 * 17
  let color = color.from_rgb(r, g, b)
  let hex = color.to_string(color)
  data.Row(hex, #(hex, r, g, b))
}

fn number(n: Int) {
  text(int.to_string(n)) |> glui.style([s.tabular_nums()])
}

type Sample =
  #(String, Int, Int, Int)

fn columns(m: Model) -> List(data.Column(Sample, Msg)) {
  [
    data.Column("hex", "Hex", width(m, "hex"), fn(c: Sample) { text(c.0) }),
    data.Column("red", "Red", width(m, "red"), fn(c: Sample) { number(c.1) }),
    data.Column("green", "Green", width(m, "green"), fn(c: Sample) {
      number(c.2)
    }),
    data.Column("blue", "Blue", width(m, "blue"), fn(c: Sample) { number(c.3) }),
  ]
}

pub fn view(m: Model) {
  let grid =
    data.Grid(
      "colors",
      "No colors",
      window(m),
      columns(m),
      ["hex", "red", "green", "blue"],
      Some(m.sort),
      m.cursor,
      m.focus,
      fn(rank) {
        let n = index(m.sort, rank)
        data.GridRow(sample(n), set.contains(m.selected, n))
      },
      Grid,
    )
  let roots = [
    data.TreeItem("colors", "Colors", [
      data.TreeItem("neutral", "Neutral tones", [
        data.TreeItem("ink", "Ink", []),
        data.TreeItem("paper", "Paper", []),
      ]),
      data.TreeItem("accent", "Accent colors", []),
    ]),
    data.TreeItem("type", "Typography", [
      data.TreeItem("size", "Font size", []),
      data.TreeItem("weight", "Weight", []),
    ]),
  ]
  let page = data.page(total, m.page, 4)
  let assert Ok(locale) = i18n.parse("en")
  column([
    row([
      heading(3, "Data grid"),
      muted(
        "4,096 colors · " <> int.to_string(set.size(m.selected)) <> " selected",
      ),
    ])
      |> glui.style([s.gap(4)]),
    muted(
      "Click a heading to sort, drag a divider to resize, or select rows with Space.",
    ),
    data_grid.data_grid(grid) |> glui.label("Color samples"),
    heading(3, "Tree"),
    tree.tree_view(
      "tokens",
      "No tokens",
      roots,
      set.contains(m.expanded, _),
      m.active,
      Tree,
    )
      |> glui.style([t.border(t.Border), t.rounded(t.RadiusMd), s.p(2)]),
    heading(3, "Table"),
    table.table(
      "samples",
      "No samples",
      grid.columns,
      data.page_items(page, fn(rank) { sample(index(m.sort, rank)) }),
    ),
    pagination.pagination(
      "sample-page",
      locale,
      pagination.pagination_symbols(),
      page,
      Page,
    ),
  ])
  |> glui.style([s.gap(4)])
}
