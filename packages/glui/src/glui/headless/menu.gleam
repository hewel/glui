//// Menus emit command IDs. Checked values and child menu states belong to the caller.

import gleam/int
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

pub type ItemKind {
  ActionItem
  CheckboxItem(checked: glui.CheckState)
  RadioItem(checked: Bool)
  SubTriggerItem(submenu_id: String)
}

pub type Entry {
  Entry(item: collection.Item, kind: ItemKind, close_on_select: Bool)
}

pub fn action_item(id: String, label: String, disabled: Bool) -> Entry {
  Entry(collection.Item(id, label, disabled), ActionItem, True)
}

pub fn checkbox_item_entry(
  id: String,
  label: String,
  checked: glui.CheckState,
  disabled: Bool,
) -> Entry {
  Entry(collection.Item(id, label, disabled), CheckboxItem(checked), False)
}

pub fn radio_item_entry(
  id: String,
  label: String,
  checked: Bool,
  disabled: Bool,
) -> Entry {
  Entry(collection.Item(id, label, disabled), RadioItem(checked), False)
}

pub fn sub_trigger_entry(
  id: String,
  label: String,
  submenu_id: String,
  disabled: Bool,
) -> Entry {
  Entry(collection.Item(id, label, disabled), SubTriggerItem(submenu_id), False)
}

pub type AnchorMode {
  TriggerAnchor(anchor.Placement)
  ContextPoint
}

pub type Config {
  Config(
    id: String,
    entries: List(Entry),
    parent_layer: Option(String),
    anchor_mode: AnchorMode,
    rtl: Bool,
    typeahead: typeahead.Config,
    exit_ms: Int,
    reduced_motion: Bool,
  )
}

pub fn config(id: String, entries: List(Entry)) -> Config {
  Config(
    id,
    entries,
    None,
    TriggerAnchor(anchor.placement(anchor.Bottom)),
    False,
    typeahead.config(),
    0,
    False,
  )
}

pub fn context_config(id: String, entries: List(Entry)) -> Config {
  Config(..config(id, entries), anchor_mode: ContextPoint)
}

/// Pass the parent menu's content_id as parent_layer.
pub fn submenu_config(
  id: String,
  parent_layer: String,
  entries: List(Entry),
) -> Config {
  Config(
    ..config(id, entries),
    parent_layer: Some(parent_layer),
    anchor_mode: TriggerAnchor(anchor.placement(anchor.Right)),
  )
}

pub opaque type Snapshot(context) {
  Snapshot(
    presence: presence.State,
    highlighted: Option(String),
    open_submenu: Option(String),
    anchor_point: Option(#(Int, Int)),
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
  OpenAt(Int, Int)
  Toggle
  Close(layer.Reason)
  Highlight(String)
  Navigate(navigation.Move)
  Activate(String)
  OpenSubmenu(String)
  CloseSubmenu
  Type(String)
  ClearSearch(Int)
  ExitFinished
}

pub type Intent {
  NoIntent
  Opened
  Closed(layer.Reason)
  Invoked(String)
  SubmenuOpened(String)
  SubmenuClosed
}

pub fn init() -> State {
  Snapshot(presence.init(False), None, None, None, typeahead.init())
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

pub fn open_submenu(view: Snapshot(a)) -> Option(String) {
  view.open_submenu
}

pub fn anchor_point(view: Snapshot(a)) -> Option(#(Int, Int)) {
  view.anchor_point
}

fn items(c: Config) {
  collection.from_items(list.map(c.entries, fn(entry) { entry.item }))
}

fn enabled(c: Config, id: String) {
  case list.find(c.entries, fn(entry) { entry.item.id == id }) {
    Ok(entry) if !entry.item.disabled -> Some(entry)
    _ -> None
  }
}

fn first(c: Config) {
  case list.find(c.entries, fn(entry) { !entry.item.disabled }) {
    Ok(entry) -> Some(entry.item.id)
    Error(_) -> None
  }
}

fn reconcile(state: State, c: Config) {
  case is_open(state) {
    False -> state
    True ->
      case option.then(state.highlighted, enabled(c, _)), state.open_submenu {
        None, _ -> Snapshot(..state, highlighted: first(c), open_submenu: None)
        Some(_), None -> state
        Some(Entry(_, SubTriggerItem(sub), _)), Some(id) if sub == id -> state
        _, _ -> Snapshot(..state, open_submenu: None)
      }
  }
}

// A submenu row is also the child layer's anchor and restore target.
fn dom_id(c: Config, key: String) {
  case list.find(c.entries, fn(entry) { entry.item.id == key }) {
    Ok(Entry(_, SubTriggerItem(sub), _)) -> part.id(sub, "trigger")
    _ -> part.item_id(c.id, key)
  }
}

fn focus(c: Config, target: Option(String)) {
  case target {
    Some(id) -> effect.focus(dom_id(c, id))
    None -> effect.focus(part.id(c.id, "content"))
  }
}

fn reveal(state: State, c: Config, point: Option(#(Int, Int))) {
  let target = first(c)
  let fx = focus(c, target)
  let fx = case inert(state) {
    True -> effect.batch([effect.cancel(part.id(c.id, "exit")), fx])
    False -> fx
  }
  #(
    Snapshot(presence.init(True), target, None, point, state.context),
    Opened,
    fx,
  )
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
  #(
    Snapshot(
      next,
      None,
      None,
      state.anchor_point,
      typeahead.reset(state.context),
    ),
    intent,
    fx,
  )
}

fn highlight(state: State, target: Option(String), fx: effect.Effect(Event)) {
  case state.open_submenu {
    Some(_) if target != state.highlighted -> #(
      Snapshot(..state, highlighted: target, open_submenu: None),
      SubmenuClosed,
      fx,
    )
    _ -> #(Snapshot(..state, highlighted: target), NoIntent, fx)
  }
}

fn open_child(state: State, id: String, sub: String) {
  case state.open_submenu == Some(sub) {
    True -> #(state, NoIntent, effect.none())
    False -> #(
      Snapshot(..state, highlighted: Some(id), open_submenu: Some(sub)),
      SubmenuOpened(sub),
      effect.none(),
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
      Snapshot(..state, presence: presence.finish_exit(state.presence)),
      NoIntent,
      effect.none(),
    )
    ClearSearch(gen) -> #(
      Snapshot(..state, context: typeahead.expire(state.context, gen)),
      NoIntent,
      effect.none(),
    )
    Toggle if open -> close(state, config, Closed(disclosure.Trigger))
    Open if open -> #(state, NoIntent, effect.none())
    Toggle | Open -> reveal(state, config, None)
    OpenAt(x, y) -> reveal(state, config, Some(#(x, y)))
    _ if !open -> #(state, NoIntent, effect.none())
    Close(disclosure.Escape) | CloseSubmenu if state.open_submenu != None -> #(
      Snapshot(..state, open_submenu: None),
      SubmenuClosed,
      focus(config, state.highlighted),
    )
    Close(reason) -> close(state, config, Closed(reason))
    CloseSubmenu | Type("") -> #(state, NoIntent, effect.none())
    Highlight(id) ->
      case enabled(config, id) {
        Some(_) -> highlight(state, Some(id), effect.none())
        None -> #(state, NoIntent, effect.none())
      }
    Navigate(move) -> {
      let target = navigation.move(items(config), state.highlighted, move, True)
      highlight(state, target, focus(config, target))
    }
    Activate(id) ->
      case enabled(config, id) {
        None -> #(state, NoIntent, effect.none())
        Some(Entry(_, SubTriggerItem(sub), _)) -> open_child(state, id, sub)
        Some(Entry(_, _, True)) -> close(state, config, Invoked(id))
        Some(_) -> #(
          Snapshot(..state, highlighted: Some(id), open_submenu: None),
          Invoked(id),
          effect.none(),
        )
      }
    OpenSubmenu(sub) ->
      case
        list.find(config.entries, fn(entry) {
          !entry.item.disabled && entry.kind == SubTriggerItem(sub)
        })
      {
        Ok(entry) -> open_child(state, entry.item.id, sub)
        Error(_) -> #(state, NoIntent, effect.none())
      }
    Type(char) -> {
      let #(search, found, gen) =
        typeahead.type_char(
          state.context,
          items(config),
          state.highlighted,
          char,
        )
      let next = Snapshot(..state, context: search)
      let timeout = typeahead.timeout_effect(config.typeahead, gen, ClearSearch)
      case found {
        None -> #(next, NoIntent, timeout)
        Some(_) ->
          highlight(next, found, effect.batch([focus(config, found), timeout]))
      }
    }
  }
}

pub fn connect(
  state: State,
  config: Config,
  send: fn(Event) -> msg,
) -> Parts(msg) {
  let state = reconcile(state, config)
  Snapshot(
    state.presence,
    state.highlighted,
    state.open_submenu,
    state.anchor_point,
    Bindings(config, send),
  )
}

pub fn trigger_id(parts: Parts(msg)) -> String {
  part.id(parts.context.config.id, "trigger")
}

pub fn content_id(parts: Parts(msg)) -> String {
  part.id(parts.context.config.id, "content")
}

pub fn item_id(parts: Parts(msg), key: String) -> String {
  dom_id(parts.context.config, key)
}

fn popup(node: glui.Node(msg), open: Bool, content: String) {
  node
  |> glui.has_popup(glui.MenuPopup)
  |> glui.expanded(open)
  |> glui.controls([content])
}

pub fn trigger(parts: Parts(msg)) -> part.Decorator(msg) {
  let send = parts.context.send
  fn(node) {
    node
    |> glui.id(trigger_id(parts))
    |> glui.role("button")
    |> glui.tab_index(0)
    |> popup(is_open(parts), content_id(parts))
    |> glui.listen("click", False, fn(_) { #(send(Toggle), True) })
    |> glui.listen_keys(["ArrowDown", "Enter", "Space", " "], fn(_) {
      #(send(Open), True)
    })
  }
}

pub fn context_trigger(parts: Parts(msg)) -> part.Decorator(msg) {
  let send = parts.context.send
  fn(node) {
    node
    |> glui.id(trigger_id(parts))
    |> popup(is_open(parts), content_id(parts))
    |> glui.listen("context_menu", False, fn(data) {
      let event = case string.split_once(data, ",") {
        Ok(#(x, y)) ->
          case int.parse(x), int.parse(y) {
            Ok(x), Ok(y) -> OpenAt(x, y)
            _, _ -> Open
          }
        Error(_) -> Open
      }
      #(send(event), True)
    })
  }
}

fn key_down(parts: Parts(msg), key: String) {
  let Bindings(c, send) = parts.context
  case key {
    "Tab" | "Shift+Tab" -> #(send(Close(disclosure.OutsideFocus)), False)
    "Escape" -> #(send(Close(disclosure.Escape)), True)
    "Enter" | "Space" | " " ->
      case parts.highlighted {
        Some(id) -> #(send(Activate(id)), True)
        None -> #(send(Type("")), False)
      }
    "ArrowLeft" | "ArrowRight" ->
      case { key == "ArrowLeft" } == c.rtl {
        True ->
          case option.then(parts.highlighted, enabled(c, _)) {
            Some(Entry(_, SubTriggerItem(sub), _)) -> #(
              send(OpenSubmenu(sub)),
              True,
            )
            _ -> #(send(Type("")), False)
          }
        False if parts.open_submenu != None -> #(send(CloseSubmenu), True)
        False if c.parent_layer != None -> #(
          send(Close(disclosure.Programmatic)),
          True,
        )
        False -> #(send(Type("")), False)
      }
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

pub fn content(parts: Parts(msg)) -> part.Decorator(msg) {
  let Bindings(c, send) = parts.context
  let trigger = trigger_id(parts)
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
    let node =
      node
      |> glui.role("menu")
      |> glui.labelled_by([trigger])
      |> root
      |> glui.tab_index(-1)
      |> glui.listen("key_down", False, key_down(parts, _))
    case c.anchor_mode {
      TriggerAnchor(placement) ->
        anchor.attach(node, anchor.Id(trigger), placement)
      ContextPoint -> node
    }
  }
}

fn decorate(
  parts: Parts(msg),
  item: collection.Item,
  kind: ItemKind,
) -> part.Decorator(msg) {
  let Bindings(c, send) = parts.context
  let key = item.id
  let #(id, hover, click) = case kind {
    SubTriggerItem(sub) -> #(
      part.id(sub, "trigger"),
      OpenSubmenu(sub),
      OpenSubmenu(sub),
    )
    _ -> #(part.item_id(c.id, key), Highlight(key), Activate(key))
  }
  fn(node) {
    let node =
      node |> glui.id(id) |> glui.disabled(item.disabled) |> glui.tab_index(-1)
    let node = case kind {
      ActionItem -> glui.role(node, "menuitem")
      CheckboxItem(checked) ->
        node |> glui.role("menuitemcheckbox") |> glui.checked_state(checked)
      RadioItem(checked) ->
        node |> glui.role("menuitemradio") |> glui.checked(checked)
      SubTriggerItem(sub) ->
        node
        |> glui.role("menuitem")
        |> popup(parts.open_submenu == Some(sub), part.id(sub, "content"))
    }
    case item.disabled {
      True -> node
      False ->
        node
        |> glui.on("pointer_enter", fn(_) { send(hover) })
        |> glui.listen("click", False, fn(_) { #(send(click), True) })
    }
  }
}

pub fn item(parts: Parts(msg), item: collection.Item) -> part.Decorator(msg) {
  decorate(parts, item, ActionItem)
}

pub fn sub_trigger(
  parts: Parts(msg),
  item: collection.Item,
  submenu_id: String,
) -> part.Decorator(msg) {
  decorate(parts, item, SubTriggerItem(submenu_id))
}

pub fn checkbox_item(
  parts: Parts(msg),
  item: collection.Item,
  checked: glui.CheckState,
) -> part.Decorator(msg) {
  decorate(parts, item, CheckboxItem(checked))
}

pub fn radio_item(
  parts: Parts(msg),
  item: collection.Item,
  checked: Bool,
) -> part.Decorator(msg) {
  decorate(parts, item, RadioItem(checked))
}

pub type Row(msg) {
  Row(
    item: collection.Item,
    kind: ItemKind,
    highlighted: Bool,
    decorator: part.Decorator(msg),
  )
}

pub fn rows(parts: Parts(msg)) -> List(Row(msg)) {
  list.map(parts.context.config.entries, fn(entry) {
    Row(
      entry.item,
      entry.kind,
      parts.highlighted == Some(entry.item.id),
      decorate(parts, entry.item, entry.kind),
    )
  })
}
