//// A select-only combobox. Selection is a caller-owned item ID. Typing opens
//// on a match and previews it; only choosing an option emits Selected.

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
import glui/headless/typeahead

pub type Config {
  Config(
    id: String,
    items: collection.Collection,
    selected: Option(String),
    disabled: Bool,
    parent_layer: Option(String),
    placement: anchor.Placement,
    typeahead: typeahead.Config,
    exit_ms: Int,
    reduced_motion: Bool,
  )
}

pub fn config(
  id: String,
  items: collection.Collection,
  selected: Option(String),
) -> Config {
  Config(
    id,
    items,
    selected,
    False,
    None,
    anchor.placement(anchor.Bottom)
      |> anchor.width(anchor.AtLeast)
      |> anchor.max_available_height(True),
    typeahead.config(),
    0,
    False,
  )
}

/// State and connected parts share readers, but only parts carry view bindings.
pub opaque type Snapshot(context) {
  Snapshot(
    presence: presence.State,
    highlighted: Option(String),
    context: context,
  )
}

pub type State =
  Snapshot(typeahead.State)

pub opaque type Bindings(msg) {
  Bindings(config: Config, send: fn(Event) -> msg)
}

pub type Parts(msg) =
  Snapshot(Bindings(msg))

pub type Event {
  Open
  Toggle
  Close(layer.Reason)
  Highlight(String)
  Navigate(navigation.Move)
  Choose(String)
  Type(String)
  ClearSearch(Int)
  ExitFinished
}

pub type Intent {
  NoIntent
  Opened
  Closed(layer.Reason)
  Selected(String)
}

pub fn init() -> State {
  Snapshot(presence.init(False), None, typeahead.init())
}

pub fn is_open(view: Snapshot(a)) -> Bool {
  presence.phase(view.presence) == presence.Present
}

pub fn mounted(view: Snapshot(a)) -> Bool {
  presence.mounted(view.presence)
}

pub fn inert(view: Snapshot(a)) -> Bool {
  presence.inert(view.presence)
}

pub fn highlighted(view: Snapshot(a)) -> Option(String) {
  view.highlighted
}

fn reconcile(state: State, c: Config) {
  case is_open(state) {
    True -> collection.reconcile(c.items, state.highlighted)
    False -> None
  }
}

pub fn update(
  state: State,
  event: Event,
  config: Config,
) -> #(State, Intent, effect.Effect(Event)) {
  let open = is_open(state)
  let active = reconcile(state, config)
  let state = case active == state.highlighted {
    True -> state
    False -> Snapshot(..state, highlighted: active)
  }
  let current = case open {
    True -> active
    False -> config.selected
  }
  case event {
    ExitFinished -> #(
      Snapshot(..state, presence: presence.finish_exit(state.presence)),
      NoIntent,
      effect.none(),
    )
    ClearSearch(gen) -> #(
      Snapshot(..state, context: typeahead.expire(state.context, gen)),
      NoIntent,
      effect.none(),
    )
    Close(reason) if open -> close(state, config, Closed(reason))
    Toggle if open -> close(state, config, Closed(disclosure.Trigger))
    Open if open -> #(state, NoIntent, effect.none())
    Close(_) | Type("") -> #(state, NoIntent, effect.none())
    _ if config.disabled -> #(state, NoIntent, effect.none())
    Open | Toggle ->
      reveal(state, config, collection.reconcile(config.items, config.selected))
    Navigate(move) ->
      reveal(state, config, navigation.move(config.items, current, move, False))
    Highlight(id) ->
      case open && collection.is_enabled(config.items, id) {
        True -> #(
          Snapshot(..state, highlighted: Some(id)),
          NoIntent,
          effect.none(),
        )
        False -> #(state, NoIntent, effect.none())
      }
    Choose(id) ->
      case collection.is_enabled(config.items, id) {
        True -> close(state, config, Selected(id))
        False -> #(state, NoIntent, effect.none())
      }
    Type(char) -> {
      let #(search, found, gen) =
        typeahead.type_char(state.context, config.items, current, char)
      let next = Snapshot(..state, context: search)
      let timeout = typeahead.timeout_effect(config.typeahead, gen, ClearSearch)
      case found {
        None -> #(next, NoIntent, timeout)
        Some(_) -> {
          let #(next, intent, fx) = reveal(next, config, found)
          #(next, intent, effect.batch([fx, timeout]))
        }
      }
    }
  }
}

fn reveal(state: State, c: Config, target: Option(String)) {
  case target {
    None -> #(state, NoIntent, effect.none())
    Some(id) -> {
      let scroll = effect.scroll_into_view(part.item_id(c.id, id))
      let fx = case inert(state) {
        True -> effect.batch([effect.cancel(part.id(c.id, "exit")), scroll])
        False -> scroll
      }
      let intent = case is_open(state) {
        True -> NoIntent
        False -> Opened
      }
      #(Snapshot(presence.init(True), target, state.context), intent, fx)
    }
  }
}

fn close(state: State, c: Config, intent: Intent) {
  let next =
    presence.sync(state.presence, False, c.reduced_motion || c.exit_ms <= 0)
  let fx = case presence.inert(next) {
    True ->
      presence.complete_after(
        c.exit_ms,
        c.reduced_motion,
        part.id(c.id, "exit"),
        ExitFinished,
      )
    False -> effect.none()
  }
  #(Snapshot(next, None, typeahead.reset(state.context)), intent, fx)
}

pub fn connect(
  state: State,
  config: Config,
  send: fn(Event) -> msg,
) -> Parts(msg) {
  Snapshot(state.presence, reconcile(state, config), Bindings(config, send))
}

pub fn selected(parts: Parts(msg)) -> Option(String) {
  parts.context.config.selected
}

pub fn selected_item(parts: Parts(msg)) -> Option(collection.Item) {
  option.then(selected(parts), collection.get(parts.context.config.items, _))
}

pub fn trigger_id(parts: Parts(msg)) -> String {
  part.id(parts.context.config.id, "trigger")
}

pub fn content_id(parts: Parts(msg)) -> String {
  part.id(parts.context.config.id, "content")
}

pub fn item_id(parts: Parts(msg), key: String) -> String {
  part.item_id(parts.context.config.id, key)
}

pub fn trigger(parts: Parts(msg)) -> part.Decorator(msg) {
  let send = parts.context.send
  let disabled = parts.context.config.disabled
  let id = trigger_id(parts)
  let content = content_id(parts)
  let open = is_open(parts)
  let active = highlighted(parts)
  let descendant = option.map(active, item_id(parts, _))
  fn(node) {
    let node =
      node
      |> glui.id(id)
      |> glui.role("combobox")
      |> glui.has_popup(glui.ListboxPopup)
      |> glui.expanded(open)
      |> glui.controls([content])
      |> glui.disabled(disabled)
      |> glui.tab_index(0)
    let node = case descendant {
      Some(id) -> glui.active_descendant(node, id)
      None -> node
    }
    case disabled {
      True -> node
      False ->
        node
        |> glui.listen("click", False, fn(_) { #(send(Toggle), True) })
        |> glui.listen("expand", False, fn(_) { #(send(Open), True) })
        |> glui.listen("collapse", False, fn(_) {
          #(send(Close(disclosure.Programmatic)), True)
        })
        |> glui.listen("key_down", False, fn(key) {
          key_down(key, open, active, send)
        })
    }
  }
}

fn key_down(
  key: String,
  open: Bool,
  active: Option(String),
  send: fn(Event) -> msg,
) {
  case key {
    "Enter" | "Space" | " " ->
      case active {
        Some(id) -> #(send(Choose(id)), True)
        None -> #(send(Toggle), True)
      }
    "Tab" | "Shift+Tab" -> #(send(Close(disclosure.OutsideFocus)), False)
    "Escape" -> #(send(Close(disclosure.Escape)), open)
    _ ->
      case navigation.key_to_move(key, glui.Vertical, False) {
        Some(move) -> #(send(Navigate(move)), True)
        None ->
          case string.length(key) == 1 && string.trim(key) != "" {
            True -> #(send(Type(key)), True)
            False -> #(send(Type("")), False)
          }
      }
  }
}

pub fn value(_parts: Parts(msg)) -> part.Decorator(msg) {
  part.identity()
}

pub fn content(parts: Parts(msg)) -> part.Decorator(msg) {
  let Bindings(c, send) = parts.context
  let trigger = trigger_id(parts)
  let placement = c.placement
  let root =
    layer.root(
      layer.Config(
        ..layer.non_modal(content_id(parts)),
        parent: c.parent_layer,
        trigger: Some(trigger),
        inert: inert(parts),
      ),
      fn(reason) { send(Close(reason)) },
    )
  fn(node) {
    node
    |> glui.role("listbox")
    |> glui.labelled_by([trigger])
    |> root
    |> anchor.attach(anchor.Id(trigger), placement)
    |> glui.tab_index(-1)
  }
}

pub fn item(parts: Parts(msg), item: collection.Item) -> part.Decorator(msg) {
  let Bindings(c, send) = parts.context
  let key = item.id
  let id = item_id(parts, key)
  let position = collection.position(c.items, key)
  let size = collection.size(c.items)
  let chosen = c.selected == Some(key)
  let disabled = item.disabled || c.disabled
  fn(node) {
    let node =
      node
      |> glui.id(id)
      |> glui.role("option")
      |> glui.selected(chosen)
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
        |> glui.on("pointer_enter", fn(_) { send(Highlight(key)) })
        |> glui.listen("click", False, fn(_) { #(send(Choose(key)), True) })
    }
  }
}

pub fn indicator(_parts: Parts(msg), _item_id: String) -> part.Decorator(msg) {
  fn(node) { glui.attr(node, "a11y_hidden", "true") }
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
  list.map(collection.items(parts.context.config.items), fn(entry) {
    Row(
      entry,
      selected(parts) == Some(entry.id),
      highlighted(parts) == Some(entry.id),
      item(parts, entry),
    )
  })
}
