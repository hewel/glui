//// Editable combobox. The caller owns the query, filtered results and selection.

import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import glui
import glui/anchor
import glui/effect
import glui/headless/collection
import glui/headless/disclosure
import glui/headless/layer
import glui/headless/navigation
import glui/headless/part
import glui/headless/presence

pub fn filter_items(
  items: List(collection.Item),
  query: String,
) -> collection.Collection {
  let query = query |> string.trim |> string.lowercase
  case query {
    "" -> collection.from_items(items)
    _ ->
      items
      |> list.filter(fn(item) {
        string.contains(string.lowercase(item.label), query)
      })
      |> collection.from_items
  }
}

pub type Config {
  Config(
    id: String,
    items: collection.Collection,
    query: String,
    selected: Option(String),
    disabled: Bool,
    parent_layer: Option(String),
    placement: anchor.Placement,
    open_on_focus: Bool,
    exit_ms: Int,
    reduced_motion: Bool,
  )
}

pub fn config(
  id: String,
  items: collection.Collection,
  query: String,
  selected: Option(String),
) -> Config {
  Config(
    id,
    items,
    query,
    selected,
    False,
    None,
    anchor.placement(anchor.Bottom)
      |> anchor.width(anchor.AtLeast)
      |> anchor.max_available_height(True),
    False,
    0,
    False,
  )
}

pub opaque type State {
  State(presence: presence.State, highlighted: Option(String))
}

pub fn init() -> State {
  State(presence.init(False), None)
}

pub fn is_open(state: State) -> Bool {
  presence.phase(state.presence) == presence.Present
}

pub fn mounted(state: State) -> Bool {
  presence.mounted(state.presence)
}

pub fn inert(state: State) -> Bool {
  presence.inert(state.presence)
}

pub fn highlighted(state: State) -> Option(String) {
  state.highlighted
}

pub type Event {
  InputChanged(String)
  Focus
  Open
  Toggle
  Close(layer.Reason)
  Highlight(String)
  Navigate(navigation.Move)
  Choose(String)
  Submit
  Clear
  ExitFinished
}

pub type Intent {
  NoIntent
  QueryChanged(String)
  Opened
  Closed(layer.Reason)
  Selected(String)
  Cleared
}

fn reconcile(state: State, c: Config) {
  case is_open(state) {
    False -> state
    True ->
      State(
        ..state,
        highlighted: collection.reconcile(c.items, state.highlighted),
      )
  }
}

pub fn update(
  state: State,
  event: Event,
  config: Config,
) -> #(State, Intent, effect.Effect(Event)) {
  let state = reconcile(state, config)
  let open = is_open(state)
  case event {
    ExitFinished -> #(
      State(..state, presence: presence.finish_exit(state.presence)),
      NoIntent,
      effect.none(),
    )
    Close(reason) if open -> close(state, config, Closed(reason))
    Close(_) -> #(state, NoIntent, effect.none())
    _ if config.disabled -> #(state, NoIntent, effect.none())
    Toggle if open -> close(state, config, Closed(disclosure.Trigger))
    Focus if !config.open_on_focus -> #(state, NoIntent, effect.none())
    Focus | Open if open -> #(state, NoIntent, effect.none())
    Focus | Open | Toggle ->
      reveal(
        state,
        config,
        collection.reconcile(config.items, config.selected),
        Opened,
      )
    InputChanged(text) -> {
      let target = case open {
        True -> state.highlighted
        False -> collection.reconcile(config.items, None)
      }
      reveal(state, config, target, QueryChanged(text))
    }
    Navigate(move) -> {
      let target = navigation.move(config.items, state.highlighted, move, False)
      let intent = case open {
        True -> NoIntent
        False -> Opened
      }
      reveal(state, config, target, intent)
    }
    Highlight(id) ->
      case open && collection.is_enabled(config.items, id) {
        True -> #(
          State(..state, highlighted: Some(id)),
          NoIntent,
          effect.none(),
        )
        False -> #(state, NoIntent, effect.none())
      }
    Submit ->
      case state.highlighted {
        Some(id) -> close(state, config, Selected(id))
        None -> #(state, NoIntent, effect.none())
      }
    Choose(id) ->
      case collection.is_enabled(config.items, id) {
        True -> close(state, config, Selected(id))
        False -> #(state, NoIntent, effect.none())
      }
    Clear -> close(state, config, Cleared)
  }
}

fn reveal(state: State, c: Config, target: Option(String), intent: Intent) {
  let scroll = case target {
    Some(id) -> effect.scroll_into_view(part.item_id(c.id, id))
    None -> effect.none()
  }
  let fx = case inert(state) {
    True -> effect.batch([effect.cancel(part.id(c.id, "exit")), scroll])
    False -> scroll
  }
  #(State(presence.init(True), target), intent, fx)
}

fn close(state: State, c: Config, intent: Intent) {
  let next =
    presence.sync(state.presence, False, c.reduced_motion || c.exit_ms <= 0)
  let fx = case presence.inert(next) && !inert(state) {
    True ->
      presence.complete_after(
        c.exit_ms,
        c.reduced_motion,
        part.id(c.id, "exit"),
        ExitFinished,
      )
    False -> effect.none()
  }
  #(State(next, None), intent, fx)
}

pub opaque type Parts(msg) {
  Parts(state: State, config: Config, send: fn(Event) -> msg)
}

pub fn connect(
  state: State,
  config: Config,
  send: fn(Event) -> msg,
) -> Parts(msg) {
  Parts(reconcile(state, config), config, send)
}

pub fn parts_is_open(parts: Parts(msg)) -> Bool {
  is_open(parts.state)
}

pub fn parts_mounted(parts: Parts(msg)) -> Bool {
  mounted(parts.state)
}

pub fn parts_inert(parts: Parts(msg)) -> Bool {
  inert(parts.state)
}

pub fn parts_highlighted(parts: Parts(msg)) -> Option(String) {
  highlighted(parts.state)
}

pub fn parts_selected(parts: Parts(msg)) -> Option(String) {
  parts.config.selected
}

pub fn parts_query(parts: Parts(msg)) -> String {
  parts.config.query
}

pub fn is_empty(parts: Parts(msg)) -> Bool {
  collection.size(parts.config.items) == 0
}

pub fn shell_id(parts: Parts(msg)) -> String {
  part.id(parts.config.id, "shell")
}

pub fn input_id(parts: Parts(msg)) -> String {
  part.id(parts.config.id, "input")
}

pub fn trigger_id(parts: Parts(msg)) -> String {
  part.id(parts.config.id, "trigger")
}

pub fn content_id(parts: Parts(msg)) -> String {
  part.id(parts.config.id, "content")
}

pub fn item_id(parts: Parts(msg), key: String) -> String {
  part.item_id(parts.config.id, key)
}

@internal
pub fn editable(
  node: glui.Node(msg),
  id: String,
  list_id: String,
  open: Bool,
  descendant: Option(String),
) -> glui.Node(msg) {
  let node =
    node
    |> glui.id(id)
    |> glui.role("combobox")
    |> glui.has_popup(glui.ListboxPopup)
    |> glui.expanded(open)
    |> glui.controls([list_id])
  case descendant {
    Some(id) -> glui.active_descendant(node, id)
    None -> node
  }
}

/// Identifies the wrapper around the input and its adjacent controls.
pub fn shell(parts: Parts(msg)) -> part.Decorator(msg) {
  let id = shell_id(parts)
  glui.id(_, id)
}

pub fn input(parts: Parts(msg)) -> part.Decorator(msg) {
  let send = parts.send
  let open = parts_is_open(parts)
  let descendant = option.map(parts_highlighted(parts), item_id(parts, _))
  fn(node) {
    let node =
      node
      |> editable(input_id(parts), content_id(parts), open, descendant)
      |> glui.disabled(parts.config.disabled)
    case parts.config.disabled {
      True -> node
      False -> {
        let node = case parts.config.open_on_focus {
          True -> glui.on(node, "focus", fn(_) { send(Focus) })
          False -> node
        }
        glui.listen_keys(
          node,
          ["ArrowDown", "ArrowUp", "Escape", "Tab", "Shift+Tab", "Enter"],
          fn(key) {
            case key {
              "ArrowDown" -> #(send(Navigate(navigation.Next)), True)
              "ArrowUp" -> #(send(Navigate(navigation.Previous)), True)
              "Escape" -> #(send(Close(disclosure.Escape)), open)
              "Tab" | "Shift+Tab" -> #(
                send(Close(disclosure.OutsideFocus)),
                False,
              )
              _ -> #(send(Submit), True)
            }
          },
        )
      }
    }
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

pub fn trigger(parts: Parts(msg)) -> part.Decorator(msg) {
  let send = parts.send
  fn(node) {
    let node =
      node
      |> glui.id(trigger_id(parts))
      |> glui.tab_index(-1)
      |> glui.disabled(parts.config.disabled)
    case parts.config.disabled {
      True -> node
      False ->
        glui.listen(node, "click", False, fn(_) { #(send(Toggle), True) })
    }
  }
}

pub fn clear(parts: Parts(msg)) -> part.Decorator(msg) {
  let send = parts.send
  fn(node) {
    case parts.config.disabled {
      True -> glui.disabled(node, True)
      False -> glui.listen(node, "click", False, fn(_) { #(send(Clear), True) })
    }
  }
}

pub fn content(parts: Parts(msg)) -> part.Decorator(msg) {
  content_for(parts, input_id(parts))
}

/// Uses `anchor_id` for placement and outside interactions. Pass `shell_id(parts)`
/// to include the entire shell while keeping the input as the listbox label.
pub fn content_for(parts: Parts(msg), anchor_id: String) -> part.Decorator(msg) {
  let send = parts.send
  let input = input_id(parts)
  let placement = parts.config.placement
  let root =
    layer.root(
      layer.Config(
        ..layer.non_modal(content_id(parts)),
        parent: parts.config.parent_layer,
        trigger: Some(anchor_id),
        inert: parts_inert(parts),
      ),
      fn(reason) { send(Close(reason)) },
    )
  fn(node) {
    node
    |> glui.role("listbox")
    |> glui.labelled_by([input])
    |> root
    |> anchor.attach(anchor.Id(anchor_id), placement)
    |> glui.tab_index(-1)
  }
}

@internal
pub fn option_row(
  items: collection.Collection,
  key: String,
  id: String,
  selected: Bool,
  disabled: Bool,
  highlight: fn(String) -> msg,
  choose: fn(String) -> msg,
) -> part.Decorator(msg) {
  let size = collection.size(items)
  let position = collection.position(items, key)
  fn(node) {
    let node =
      node
      |> glui.id(id)
      |> glui.role("option")
      |> glui.selected(selected)
      |> glui.set_size(size)
      |> glui.disabled(disabled)
      |> glui.tab_index(-1)
    let node = case position {
      Some(index) -> glui.pos_in_set(node, index)
      None -> node
    }
    case disabled {
      True -> node
      False ->
        node
        |> glui.on("pointer_enter", fn(_) { highlight(key) })
        |> glui.listen("click", False, fn(_) { #(choose(key), True) })
    }
  }
}

pub fn item(parts: Parts(msg), item: collection.Item) -> part.Decorator(msg) {
  let send = parts.send
  option_row(
    parts.config.items,
    item.id,
    item_id(parts, item.id),
    parts_selected(parts) == Some(item.id),
    parts.config.disabled || item.disabled,
    fn(id) { send(Highlight(id)) },
    fn(id) { send(Choose(id)) },
  )
}

pub type Row(msg) {
  Row(
    item: collection.Item,
    selected: Bool,
    highlighted: Bool,
    decorator: part.Decorator(msg),
  )
}

pub fn rows(parts: Parts(msg)) -> List(Row(msg)) {
  list.map(collection.items(parts.config.items), fn(entry) {
    Row(
      entry,
      parts_selected(parts) == Some(entry.id),
      parts_highlighted(parts) == Some(entry.id),
      item(parts, entry),
    )
  })
}
