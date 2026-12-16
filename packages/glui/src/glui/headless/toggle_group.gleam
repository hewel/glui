import gleam/list
import gleam/option.{type Option, None, Some}
import glui
import glui/headless/collection
import glui/headless/part
import glui/headless/radio_group.{group_item, listen_moves}

pub type Selection {
  Single(Option(String))
  Multiple(List(String))
}

pub type Mode {
  SingleMode
  MultipleMode
}

/// `allow_deselect` controls whether a single selection may be cleared.
pub fn toggle_selection(
  selection: Selection,
  id: String,
  allow_deselect: Bool,
) -> Selection {
  case selection {
    Single(Some(current)) if current == id && allow_deselect -> Single(None)
    Single(_) -> Single(Some(id))
    Multiple(ids) ->
      case list.contains(ids, id) {
        True -> Multiple(list.filter(ids, fn(value) { value != id }))
        False -> Multiple(list.append(ids, [id]))
      }
  }
}

pub type Config(msg) {
  Config(
    id: String,
    items: collection.Collection,
    selection: Selection,
    allow_deselect: Bool,
    orientation: glui.Orientation,
    rtl: Bool,
    disabled: Bool,
    on_change: fn(Selection) -> msg,
  )
}

pub opaque type Parts(msg) {
  Parts(
    config: Config(msg),
    focus: Option(#(Option(String), fn(String) -> msg)),
  )
}

/// Single selection follows focus. Without a separate focus model, multiple
/// selections remain independently tabbable so no button becomes unreachable.
pub fn connect(config: Config(msg)) -> Parts(msg) {
  case config.selection {
    Single(selected) ->
      connect_with_focus(config, selected, fn(id) {
        config.on_change(Single(Some(id)))
      })
    Multiple(_) -> Parts(config, None)
  }
}

/// Control the roving stop independently of which buttons are pressed.
pub fn connect_with_focus(
  config: Config(msg),
  active: Option(String),
  on_focus: fn(String) -> msg,
) -> Parts(msg) {
  Parts(config, Some(#(collection.reconcile(config.items, active), on_focus)))
}

pub fn is_pressed(parts: Parts(msg), id: String) -> Bool {
  case parts.config.selection {
    Single(selected) -> selected == Some(id)
    Multiple(ids) -> list.contains(ids, id)
  }
}

pub fn root(parts: Parts(msg)) -> part.Decorator(msg) {
  fn(node) {
    node
    |> glui.id(parts.config.id)
    |> glui.role("group")
    |> glui.orientation(parts.config.orientation)
    |> glui.roving(True)
    |> glui.disabled(parts.config.disabled)
  }
}

pub fn item(parts: Parts(msg), item: collection.Item) -> part.Decorator(msg) {
  let c = parts.config
  fn(node) {
    let disabled = c.disabled || item.disabled
    let stop = case parts.focus {
      None -> True
      Some(#(active, _)) -> active == Some(item.id)
    }
    let node =
      node
      |> glui.id(part.item_id(c.id, item.id))
      |> glui.role("button")
      |> glui.pressed(case is_pressed(parts, item.id) {
        True -> glui.Checked
        False -> glui.Unchecked
      })
      |> group_item(c.items, item.id, disabled, stop)
    case disabled {
      True -> node
      False -> {
        let node =
          glui.listen(node, "click", False, fn(_) {
            #(
              c.on_change(toggle_selection(
                c.selection,
                item.id,
                c.allow_deselect,
              )),
              True,
            )
          })
        case parts.focus {
          None -> node
          Some(#(_, change)) ->
            listen_moves(
              node,
              c.items,
              item.id,
              c.orientation,
              c.rtl,
              True,
              change,
            )
        }
      }
    }
  }
}
