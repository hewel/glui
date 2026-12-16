//// Always-visible command list. A surrounding dialog can handle Closed.

import gleam/list
import gleam/option.{type Option, None, Some}
import glui
import glui/effect
import glui/headless/collection
import glui/headless/combobox
import glui/headless/disclosure
import glui/headless/layer
import glui/headless/navigation
import glui/headless/part

pub type Config {
  Config(id: String, items: collection.Collection, query: String, loop: Bool)
}

pub fn config(
  id: String,
  items: collection.Collection,
  query: String,
) -> Config {
  Config(id, items, query, True)
}

pub opaque type State {
  State(highlighted: Option(String))
}

pub fn init() -> State {
  State(None)
}

pub fn highlighted(state: State) -> Option(String) {
  state.highlighted
}

pub type Event {
  InputChanged(String)
  Highlight(String)
  Navigate(navigation.Move)
  Invoke(String)
  Submit
  Escape
}

pub type Intent {
  NoIntent
  QueryChanged(String)
  Invoked(String)
  Closed(layer.Reason)
}

pub fn update(
  state: State,
  event: Event,
  config: Config,
) -> #(State, Intent, effect.Effect(Event)) {
  let active = collection.reconcile(config.items, state.highlighted)
  let state = State(active)
  case event {
    InputChanged(text) -> #(state, QueryChanged(text), effect.none())
    Escape -> #(state, Closed(disclosure.Escape), effect.none())
    Highlight(id) ->
      case collection.is_enabled(config.items, id) {
        True -> #(State(Some(id)), NoIntent, effect.none())
        False -> #(state, NoIntent, effect.none())
      }
    Navigate(move) -> {
      let next = navigation.move(config.items, active, move, config.loop)
      let fx = case next {
        Some(id) -> effect.scroll_into_view(part.item_id(config.id, id))
        None -> effect.none()
      }
      #(State(next), NoIntent, fx)
    }
    Submit ->
      case active {
        Some(id) -> #(state, Invoked(id), effect.none())
        None -> #(state, NoIntent, effect.none())
      }
    Invoke(id) ->
      case collection.is_enabled(config.items, id) {
        True -> #(state, Invoked(id), effect.none())
        False -> #(state, NoIntent, effect.none())
      }
  }
}

pub opaque type Parts(msg) {
  Parts(config: Config, highlighted: Option(String), send: fn(Event) -> msg)
}

pub fn connect(
  state: State,
  config: Config,
  send: fn(Event) -> msg,
) -> Parts(msg) {
  Parts(config, collection.reconcile(config.items, state.highlighted), send)
}

pub fn parts_highlighted(parts: Parts(msg)) -> Option(String) {
  parts.highlighted
}

pub fn parts_query(parts: Parts(msg)) -> String {
  parts.config.query
}

pub fn is_empty(parts: Parts(msg)) -> Bool {
  collection.size(parts.config.items) == 0
}

pub fn input_id(parts: Parts(msg)) -> String {
  part.id(parts.config.id, "input")
}

pub fn list_id(parts: Parts(msg)) -> String {
  part.id(parts.config.id, "list")
}

pub fn item_id(parts: Parts(msg), key: String) -> String {
  part.item_id(parts.config.id, key)
}

pub fn input(parts: Parts(msg)) -> part.Decorator(msg) {
  let send = parts.send
  let descendant = option.map(parts.highlighted, item_id(parts, _))
  fn(node) {
    node
    |> combobox.editable(input_id(parts), list_id(parts), True, descendant)
    |> glui.listen_keys(["ArrowDown", "ArrowUp", "Enter", "Escape"], fn(key) {
      let event = case key {
        "ArrowDown" -> Navigate(navigation.Next)
        "ArrowUp" -> Navigate(navigation.Previous)
        "Escape" -> Escape
        _ -> Submit
      }
      #(send(event), True)
    })
  }
}

pub fn input_node(parts: Parts(msg), placeholder: String) -> glui.Node(msg) {
  let send = parts.send
  let decorate = input(parts)
  glui.input(
    parts_query(parts),
    placeholder,
    fn(text) { send(InputChanged(text)) },
    send(Submit),
  )
  |> decorate
}

pub fn list(parts: Parts(msg)) -> part.Decorator(msg) {
  fn(node) {
    node
    |> glui.id(list_id(parts))
    |> glui.role("listbox")
    |> glui.labelled_by([input_id(parts)])
  }
}

pub fn group(id: String, heading_id: String) -> part.Decorator(msg) {
  fn(node) {
    node |> glui.id(id) |> glui.role("group") |> glui.labelled_by([heading_id])
  }
}

pub fn item(parts: Parts(msg), item: collection.Item) -> part.Decorator(msg) {
  let send = parts.send
  combobox.option_row(
    parts.config.items,
    item.id,
    item_id(parts, item.id),
    parts.highlighted == Some(item.id),
    item.disabled,
    fn(id) { send(Highlight(id)) },
    fn(id) { send(Invoke(id)) },
  )
}

pub fn empty(_parts: Parts(msg)) -> part.Decorator(msg) {
  fn(node) { node |> glui.role("status") |> glui.a11y_live("polite") }
}

pub type Row(msg) {
  Row(item: collection.Item, highlighted: Bool, decorator: part.Decorator(msg))
}

pub fn rows(parts: Parts(msg)) -> List(Row(msg)) {
  list.map(collection.items(parts.config.items), fn(entry) {
    Row(entry, parts.highlighted == Some(entry.id), item(parts, entry))
  })
}
