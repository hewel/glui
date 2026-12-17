import gleam/list
import gleam/option.{type Option, None, Some}
import glui
import glui/assets
import glui/data.{
  type TreeAction, type TreeItem, type TreeNode, ChooseNode, IgnoreTreeAction,
  SetExpanded, TreeItem,
}
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/table
import glui_shadcn/tokens as t
import glui_shadcn/typography

pub type Styles {
  Styles(
    root: List(Style),
    item: List(Style),
    marker: List(Style),
    label: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [])
}

/// Render a collapsible tree with roving focus, arrow keys and Home/End. Tell
/// the view which branches are expanded and which visible item is active.
pub fn tree_view(
  id: String,
  empty: String,
  roots: List(TreeItem),
  expanded: fn(String) -> Bool,
  active: Option(String),
  on_action: fn(TreeAction) -> msg,
) -> glui.Node(msg) {
  tree_view_with(id, empty, roots, expanded, active, on_action, styles())
}

pub fn tree_view_with(
  id: String,
  empty: String,
  roots: List(TreeItem),
  expanded: fn(String) -> Bool,
  active: Option(String),
  on_action: fn(TreeAction) -> msg,
  styles: Styles,
) -> glui.Node(msg) {
  let branches = data.tree_nodes(roots, expanded)
  let nodes = case branches {
    [] -> table.empty_rows(empty)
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
        tree_row(
          id,
          branch,
          branches,
          index,
          current,
          active,
          on_action,
          styles,
        )
      })
    }
  }
  glui.column(nodes)
  |> glui.id(id)
  |> glui.role("tree")
  |> glui.style([
    s.w_percent(100),
    s.stretch(),
    s.start(),
    s.min_w(0),
    s.clip(),
    ..styles.root
  ])
}

fn tree_row(
  id: String,
  branch: TreeNode,
  branches: List(TreeNode),
  index: Int,
  current: String,
  active: Option(String),
  on_action: fn(TreeAction) -> msg,
  styles: Styles,
) -> glui.Node(msg) {
  let TreeItem(key, label, children) = branch.item
  let #(marker, activate) = case children, branch.open {
    [], _ -> #(glui.row([]) |> glui.style([s.w(4)]), ChooseNode(key))
    _, open -> #(
      assets.icon(assets.ChevronRight, "")
        |> glui.style([
          s.rotate(case open {
            True -> 90
            False -> 0
          }),
          s.transition(m.Rotate, over: t.toggle),
        ]),
      SetExpanded(key, !open),
    )
  }
  let node =
    glui.row([
      marker |> glui.style(styles.marker),
      typography.text(label)
        |> glui.style([s.truncate(), s.min_w(0), s.shrink(), ..styles.label]),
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
    let action = data.tree_key(key, branch, branches, index)
    #(on_action(action), action != IgnoreTreeAction)
  })
  |> glui.style([
    s.h_px(36),
    s.w_percent(100),
    s.start(),
    s.items_center(),
    t.bg(t.Card),
    s.border_bottom_token(-1, t.color_token(t.BorderSubtle)),
    s.hover([t.bg(t.Accent)]),
    s.selected([t.bg(t.SelectedSurface)]),
    control.feedback(),
    s.gap(2),
    s.padding(0, 12, 0, 16 + branch.depth * 20),
    s.min_w(0),
    s.focus_visible([s.ring_inset_token(2, t.color_token(t.Ring))]),
    ..styles.item
  ])
}
