import gleam/list
import glui
import glui/headless/collection
import glui/headless/part

pub type Mode {
  Single(collapsible: Bool)
  Multiple
}

pub type Event {
  Toggle(String)
  Open(String)
  Close(String)
}

/// Both the reducer and connected parts expose the same expansion queries.
pub opaque type Accordion(context) {
  Accordion(ids: List(String), context: context)
}

pub type State =
  Accordion(Nil)

pub fn init(expanded: List(String)) -> State {
  Accordion(expanded, Nil)
}

pub fn expanded(state: Accordion(context)) -> List(String) {
  state.ids
}

pub fn is_expanded(state: Accordion(context), id: String) -> Bool {
  list.contains(state.ids, id)
}

pub fn toggle_ids(
  current: List(String),
  id: String,
  mode: Mode,
) -> List(String) {
  case list.contains(current, id) {
    True -> close(current, id, mode)
    False -> open(current, id, mode)
  }
}

fn open(current: List(String), id: String, mode: Mode) -> List(String) {
  case mode {
    Single(_) -> [id]
    Multiple -> list.append(current, [id])
  }
}

fn close(current: List(String), id: String, mode: Mode) -> List(String) {
  case mode {
    Single(False) -> current
    Single(True) | Multiple -> list.filter(current, fn(value) { value != id })
  }
}

pub fn update(
  state: State,
  event: Event,
  mode: Mode,
) -> #(State, List(String)) {
  let next = case event {
    Toggle(id) -> toggle_ids(state.ids, id, mode)
    Open(id) ->
      case is_expanded(state, id) {
        True -> state.ids
        False -> open(state.ids, id, mode)
      }
    Close(id) -> close(state.ids, id, mode)
  }
  #(init(next), next)
}

pub opaque type Controls(msg) {
  Controls(
    id: String,
    items: collection.Collection,
    mode: Mode,
    orientation: glui.Orientation,
    on_change: fn(List(String)) -> msg,
  )
}

pub type Parts(msg) =
  Accordion(Controls(msg))

pub fn connect(
  id: String,
  items: collection.Collection,
  expanded: List(String),
  mode: Mode,
  orientation: glui.Orientation,
  on_change: fn(List(String)) -> msg,
) -> Parts(msg) {
  Accordion(expanded, Controls(id, items, mode, orientation, on_change))
}

pub fn trigger_id(id: String, item_id: String) -> String {
  id <> "-trigger-" <> item_id
}

pub fn content_id(id: String, item_id: String) -> String {
  id <> "-content-" <> item_id
}

pub fn root(parts: Parts(msg)) -> part.Decorator(msg) {
  fn(node) {
    node
    |> glui.id(parts.context.id)
    |> glui.role("group")
    |> glui.orientation(parts.context.orientation)
  }
}

pub fn trigger(
  parts: Parts(msg),
  item: collection.Item,
) -> part.Decorator(msg) {
  let c = parts.context
  fn(node) {
    let disabled = item.disabled || !collection.is_enabled(c.items, item.id)
    let node =
      node
      |> glui.id(trigger_id(c.id, item.id))
      |> glui.role("button")
      |> glui.expanded(is_expanded(parts, item.id))
      |> glui.controls([content_id(c.id, item.id)])
      |> glui.disabled(disabled)
    case disabled {
      True -> glui.tab_index(node, -1)
      False ->
        node
        |> glui.tab_index(0)
        |> glui.listen("click", False, fn(_) {
          #(c.on_change(toggle_ids(parts.ids, item.id, c.mode)), True)
        })
    }
  }
}

pub fn content(parts: Parts(msg), item_id: String) -> part.Decorator(msg) {
  fn(node) {
    let node =
      node
      |> glui.id(content_id(parts.context.id, item_id))
      |> glui.role("region")
      |> glui.labelled_by([trigger_id(parts.context.id, item_id)])
    case is_expanded(parts, item_id) {
      True -> node
      False -> glui.attr(node, "a11y_hidden", "true")
    }
  }
}
