import gleam/option.{type Option, None, Some}
import glui.{type Node}
import glui/headless/collection
import glui/headless/menu as h_menu
import glui/style as s
import glui_shadcn/dropdown_menu as dropdown

pub type Styles =
  dropdown.Styles

pub fn styles() -> Styles {
  dropdown.styles()
}

pub fn trigger(parts: h_menu.Parts(msg), node: Node(msg)) -> Node(msg) {
  h_menu.context_trigger(parts)(node)
}

pub fn content(
  parts: h_menu.Parts(msg),
  children: List(Node(msg)),
) -> Node(msg) {
  content_with(parts, children, styles())
}

pub fn content_with(
  parts: h_menu.Parts(msg),
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  case h_menu.mounted(parts) {
    False -> glui.column([])
    True -> {
      let panel = dropdown.panel(children, [s.min_w(48), ..styles.content])
      let positioned = case h_menu.anchor_point(parts) {
        Some(#(x, y)) -> glui.style(panel, [s.absolute(), s.left(x), s.top(y)])
        None -> panel
      }
      h_menu.content(parts)(positioned)
    }
  }
}

pub fn item(
  parts: h_menu.Parts(msg),
  item: collection.Item,
  shortcut: Option(String),
) -> Node(msg) {
  dropdown.item(parts, item, shortcut)
}

pub fn checkbox_item(
  parts: h_menu.Parts(msg),
  item: collection.Item,
  checked: glui.CheckState,
  shortcut: Option(String),
) -> Node(msg) {
  dropdown.checkbox_item(parts, item, checked, shortcut)
}

pub fn radio_item(
  parts: h_menu.Parts(msg),
  item: collection.Item,
  checked: Bool,
  shortcut: Option(String),
) -> Node(msg) {
  dropdown.radio_item(parts, item, checked, shortcut)
}

pub fn sub_trigger(
  parts: h_menu.Parts(msg),
  item: collection.Item,
  submenu_id: String,
) -> Node(msg) {
  dropdown.sub_trigger(parts, item, submenu_id)
}

pub fn label(text: String) -> Node(msg) {
  dropdown.label(text)
}

pub fn separator() -> Node(msg) {
  dropdown.separator()
}
