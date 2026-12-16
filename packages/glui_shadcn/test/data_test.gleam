import gleam/int
import gleam/list
import gleam/option.{None, Some}
import glui.{
  type Node, Attribute, Column, Decorated, Handle, Keyed, Row, Styled, Text,
}
import glui/data
import glui/i18n
import glui_shadcn/data_grid
import glui_shadcn/pagination
import glui_shadcn/table
import glui_shadcn/tree

pub fn run() {
  grids()
  tables()
  pages()
  trees()
}

fn identity(value) {
  value
}

fn attr(node: Node(msg), name: String) -> String {
  case node {
    Decorated(_, Attribute(key, value)) if key == name -> value
    Decorated(child, _) | Styled(child, _) | Handle(child, _, _, _) ->
      attr(child, name)
    _ -> ""
  }
}

fn children(node: Node(msg)) -> List(Node(msg)) {
  case node {
    Decorated(child, _) | Styled(child, _) | Handle(child, _, _, _) ->
      children(child)
    Row(nodes) | Column(nodes) -> nodes
    Keyed(items) -> list.map(items, fn(item) { item.1() })
    _ -> []
  }
}

fn nodes(node) {
  [node, ..list.flat_map(children(node), nodes)]
}

fn by_id(root, id) {
  let assert Ok(node) =
    list.find(nodes(root), fn(node) { attr(node, "id") == id })
  node
}

fn event(node: Node(msg), name: String, raw: String) -> #(msg, Bool) {
  case node {
    Handle(_, key, _, handle) if key == name -> handle(raw)
    Handle(child, _, _, _) | Decorated(child, _) | Styled(child, _) ->
      event(child, name, raw)
    _ -> panic as { "Missing handler: " <> name }
  }
}

fn keys(node: Node(msg)) -> List(String) {
  case node {
    Keyed(items) -> list.map(items, fn(item) { item.0 })
    Handle(child, _, _, _) | Decorated(child, _) | Styled(child, _) ->
      keys(child)
    _ -> list.flat_map(children(node), keys)
  }
}

fn text(node: Node(msg)) -> List(String) {
  case node {
    Text(value) -> [value]
    Handle(child, _, _, _) | Decorated(child, _) | Styled(child, _) ->
      text(child)
    _ -> list.flat_map(children(node), text)
  }
}

fn grids() {
  let grid =
    data.Grid(
      "g",
      "Empty grid",
      data.viewport(100_000, 25, 30, 20),
      [data.Column("name", "Name", 160, glui.text)],
      ["name"],
      Some(data.Sort("name", data.Ascending)),
      1,
      False,
      fn(index) {
        assert index == 1 || index == 2
        data.GridRow(
          data.Row(int.to_string(index), int.to_string(index)),
          index == 2,
        )
      },
      identity,
    )
  let view = data_grid.data_grid(grid)
  assert attr(view, "role") == "grid"
  assert keys(view) == ["1", "2"]
  let body = by_id(view, "g-rows")
  assert attr(body, "role") == "rowgroup"
  assert event(body, "key_down", "End")
    == #(data.Browse(data.Move(data.Last)), True)
  assert event(body, "wheel", "0,20") == #(data.Scroll(20), True)
  let sort = by_id(view, "g-sort-name")
  assert attr(sort, "a11y_sort") == "ascending"
  assert attr(sort, "label") == "Name"
  assert event(sort, "click", "").0 == data.SortBy("name")
  let reversed =
    data_grid.data_grid(
      data.Grid(
        ..grid,
        sort: Some(data.Sort("name", data.Descending)),
        load: fn(index) { grid.load(3 - index) },
      ),
    )
  assert keys(reversed) == ["2", "1"]
  assert attr(by_id(reversed, "g-sort-name"), "a11y_sort") == "descending"
  let selected = by_id(reversed, "g-row-2")
  assert attr(selected, "selected") == "true"
  assert event(selected, "click", "").0 == data.ToggleAt(1)
  let handle = by_id(view, "g-resize-name")
  assert attr(handle, "role") == "separator"
  assert attr(handle, "label") == "Name"
  assert attr(handle, "a11y_value") == "160"
  assert attr(handle, "a11y_min") == "1"
  assert attr(handle, "a11y_max") == "32767"
  assert event(handle, "pointer_down", "0,20").0 == data.BeginResize("name")
  assert event(handle, "drag", "32,20,32,0,0,20")
    == #(data.DragResize("name", 32), True)
  assert event(handle, "key_down", "ArrowLeft")
    == #(data.StepResize("name", -16), True)
  assert event(handle, "pointer_up", "32,20").0 == data.EndResize
  let empty = data.Grid(..grid, window: data.viewport(0, 0, 40, 20), sort: None)
  let view = data_grid.data_grid(empty)
  assert attr(by_id(view, "g-sort-name"), "a11y_sort") == "none"
  assert text(view) == ["Name", "Empty grid"]
  assert text(data_grid.data_grid(data.Grid(..empty, empty: "", columns: [])))
    == []
}

fn tables() {
  let columns = [data.Column("name", "Name", 160, glui.text)]
  let rows = [data.Row("b", "Beta"), data.Row("a", "Alpha")]
  let view = table.table("t", "Empty table", columns, rows)
  assert keys(view) == ["b", "a"]
  assert text(view) == ["Name", "Beta", "Alpha"]
  assert attr(by_id(view, "t-row-b"), "role") == "row"
  let roles = list.map(nodes(view), attr(_, "role"))
  list.each(["table", "columnheader", "rowgroup", "cell"], fn(role) {
    assert list.contains(roles, role)
  })
  assert text(table.table("t", "Empty table", [], [])) == ["Empty table"]
  assert text(table.table("t", "", [], [])) == []
}

fn pages() {
  let assert Ok(locale) = i18n.parse("en-u-nu-arab")
  let labels = pagination.PaginationLabels("分页", "首页", "上一页", "下一页", "末页")
  let render = fn(index) {
    pagination.pagination(
      "p",
      locale,
      labels,
      data.page(25, index, 10),
      identity,
    )
  }
  let view = render(1)
  assert attr(view, "role") == "navigation"
  assert attr(view, "label") == "分页"
  assert text(view) == ["首页", "上一页", "١", "٢", "٣", "٢ / ٣", "下一页", "末页"]
  assert event(by_id(view, "p-page-3"), "click", "").0 == 2
  assert event(by_id(view, "p-previous"), "click", "").0 == 0
  assert event(by_id(view, "p-next"), "click", "").0 == 2
  assert attr(by_id(render(-1), "p-previous"), "disabled") == "true"
  assert attr(by_id(render(8), "p-next"), "disabled") == "true"
  let empty =
    pagination.pagination(
      "p",
      i18n.en(),
      pagination.pagination_symbols(),
      data.page(0, 0, 10),
      identity,
    )
  assert text(empty) == ["«", "‹", "0 / 0", "›", "»"]
  assert attr(empty, "label") == ""
  list.each(["first", "previous", "next", "last"], fn(suffix) {
    let control = by_id(empty, "p-" <> suffix)
    assert attr(control, "disabled") == "true"
    assert attr(control, "tab_index") == "-1"
  })
}

fn trees() {
  let roots = [
    data.TreeItem("a", "A", [data.TreeItem("b", "B", [])]),
    data.TreeItem("c", "C", []),
  ]
  let closed = tree.tree_view("t", "", roots, fn(_) { False }, None, identity)
  assert attr(closed, "role") == "tree"
  assert text(closed) == ["A", "C"]
  let parent = by_id(closed, "t-item-a")
  assert attr(parent, "role") == "treeitem"
  assert attr(parent, "tab_index") == "0"
  assert attr(parent, "a11y_expanded") == "false"
  assert event(parent, "click", "").0 == data.SetExpanded("a", True)
  assert event(parent, "key_down", "ArrowRight")
    == #(data.SetExpanded("a", True), True)
  let open = tree.tree_view("t", "", roots, fn(_) { True }, Some("b"), identity)
  assert text(open) == ["A", "B", "C"]
  let parent = by_id(open, "t-item-a")
  let child = by_id(open, "t-item-b")
  assert attr(parent, "a11y_expanded") == "true"
  assert attr(parent, "tab_index") == "-1"
  assert attr(child, "tab_index") == "0"
  assert attr(child, "selected") == "true"
  assert attr(child, "a11y_expanded") == ""
  assert event(parent, "key_down", "ArrowLeft")
    == #(data.SetExpanded("a", False), True)
  assert event(parent, "key_down", "ArrowRight")
    == #(data.ChooseNode("b"), True)
  list.each(
    [
      #("ArrowUp", "a"),
      #("ArrowDown", "c"),
      #("ArrowLeft", "a"),
      #("Home", "a"),
      #("End", "c"),
    ],
    fn(pair) {
      assert event(child, "key_down", pair.0)
        == #(data.ChooseNode(pair.1), True)
    },
  )
  assert event(child, "key_down", "ArrowRight")
    == #(data.IgnoreTreeAction, False)
  let empty = fn(message) {
    tree.tree_view("t", message, [], fn(_) { False }, None, identity)
  }
  assert text(empty("Empty tree")) == ["Empty tree"]
  assert text(empty("")) == []
}
