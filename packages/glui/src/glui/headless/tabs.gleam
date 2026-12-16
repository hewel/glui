import gleam/option.{type Option, Some}
import glui
import glui/headless/collection
import glui/headless/part
import glui/headless/radio_group.{group_item, listen_moves}

pub type Config(msg) {
  Config(
    id: String,
    items: collection.Collection,
    selected: Option(String),
    orientation: glui.Orientation,
    rtl: Bool,
    loop: Bool,
    on_change: fn(String) -> msg,
  )
}

pub opaque type Parts(msg) {
  Parts(config: Config(msg), stop: Option(String))
}

pub fn connect(config: Config(msg)) -> Parts(msg) {
  Parts(config, collection.reconcile(config.items, config.selected))
}

pub fn trigger_id(id: String, item_id: String) -> String {
  id <> "-tab-" <> item_id
}

pub fn panel_id(id: String, item_id: String) -> String {
  id <> "-panel-" <> item_id
}

pub fn is_selected(parts: Parts(msg), item_id: String) -> Bool {
  parts.config.selected == Some(item_id)
}

pub fn list(parts: Parts(msg)) -> part.Decorator(msg) {
  fn(node) {
    node
    |> glui.id(part.id(parts.config.id, "list"))
    |> glui.role("tablist")
    |> glui.orientation(parts.config.orientation)
    |> glui.roving(True)
  }
}

pub fn trigger(
  parts: Parts(msg),
  item: collection.Item,
) -> part.Decorator(msg) {
  let c = parts.config
  fn(node) {
    let node =
      node
      |> glui.id(trigger_id(c.id, item.id))
      |> glui.role("tab")
      |> glui.selected(is_selected(parts, item.id))
      |> glui.controls([panel_id(c.id, item.id)])
      |> group_item(
        c.items,
        item.id,
        item.disabled,
        parts.stop == Some(item.id),
      )
    case item.disabled {
      True -> node
      False ->
        node
        |> glui.listen("click", False, fn(_) { #(c.on_change(item.id), True) })
        |> listen_moves(
          c.items,
          item.id,
          c.orientation,
          c.rtl,
          c.loop,
          c.on_change,
        )
    }
  }
}

pub fn panel(parts: Parts(msg), item_id: String) -> part.Decorator(msg) {
  fn(node) {
    let node =
      node
      |> glui.id(panel_id(parts.config.id, item_id))
      |> glui.role("tabpanel")
      |> glui.labelled_by([trigger_id(parts.config.id, item_id)])
    case is_selected(parts, item_id) {
      True -> glui.tab_index(node, 0)
      False -> node |> glui.tab_index(-1) |> glui.attr("a11y_hidden", "true")
    }
  }
}
