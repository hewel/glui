import gleam/option.{type Option, Some}
import glui
import glui/headless/collection
import glui/headless/navigation
import glui/headless/part

pub type Config(msg) {
  Config(
    id: String,
    items: collection.Collection,
    selected: Option(String),
    orientation: glui.Orientation,
    rtl: Bool,
    disabled: Bool,
    on_change: fn(String) -> msg,
  )
}

pub fn config(
  id: String,
  items: collection.Collection,
  selected: Option(String),
  on_change: fn(String) -> msg,
) -> Config(msg) {
  Config(id, items, selected, glui.Horizontal, False, False, on_change)
}

pub opaque type Parts(msg) {
  Parts(config: Config(msg), stop: Option(String))
}

pub fn connect(config: Config(msg)) -> Parts(msg) {
  Parts(config, collection.reconcile(config.items, config.selected))
}

pub fn is_selected(parts: Parts(msg), id: String) -> Bool {
  parts.config.selected == Some(id)
}

pub fn is_tab_stop(parts: Parts(msg), id: String) -> Bool {
  !parts.config.disabled && parts.stop == Some(id)
}

pub fn root(parts: Parts(msg)) -> part.Decorator(msg) {
  fn(node) {
    node
    |> glui.id(parts.config.id)
    |> glui.role("radiogroup")
    |> glui.orientation(parts.config.orientation)
    |> glui.roving(True)
    |> glui.disabled(parts.config.disabled)
  }
}

pub fn item(parts: Parts(msg), item: collection.Item) -> part.Decorator(msg) {
  let c = parts.config
  fn(node) {
    let disabled = c.disabled || item.disabled
    let node =
      node
      |> glui.id(part.item_id(c.id, item.id))
      |> glui.role("radio")
      |> glui.checked(is_selected(parts, item.id))
      |> group_item(c.items, item.id, disabled, is_tab_stop(parts, item.id))
    case disabled {
      True -> node
      False ->
        node
        |> glui.listen("click", False, fn(_) { #(c.on_change(item.id), True) })
        |> listen_moves(
          c.items,
          item.id,
          c.orientation,
          c.rtl,
          True,
          c.on_change,
        )
    }
  }
}

@internal
pub fn group_item(
  node: glui.Node(msg),
  items: collection.Collection,
  id: String,
  disabled: Bool,
  stop: Bool,
) -> glui.Node(msg) {
  let assert Some(position) = collection.position(items, id)
  node
  |> glui.pos_in_set(position)
  |> glui.set_size(collection.size(items))
  |> glui.disabled(disabled)
  |> glui.tab_index(case stop && !disabled {
    True -> 0
    False -> -1
  })
}

@internal
pub fn listen_moves(
  node: glui.Node(msg),
  items: collection.Collection,
  id: String,
  orientation: glui.Orientation,
  rtl: Bool,
  wrap: Bool,
  change: fn(String) -> msg,
) -> glui.Node(msg) {
  let keys = case orientation {
    glui.Horizontal -> ["ArrowLeft", "ArrowRight", "Home", "End"]
    glui.Vertical -> ["ArrowUp", "ArrowDown", "Home", "End"]
  }
  glui.listen_keys(node, keys, fn(key) {
    let assert Some(step) = navigation.key_to_move(key, orientation, rtl)
    let assert Some(next) = navigation.move(items, Some(id), step, wrap)
    #(change(next), True)
  })
}
