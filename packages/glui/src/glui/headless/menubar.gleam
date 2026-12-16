//// Each trigger ID names the menu to open. Route MenuOpened to that menu's Open event.

import gleam/option.{type Option, None, Some}
import glui
import glui/effect
import glui/headless/collection
import glui/headless/disclosure
import glui/headless/layer
import glui/headless/navigation
import glui/headless/part

pub type Config {
  Config(id: String, menus: collection.Collection)
}

pub fn config(id: String, menus: collection.Collection) -> Config {
  Config(id, menus)
}

pub opaque type State {
  State(active: Option(String), open: Bool)
}

pub fn init() -> State {
  State(None, False)
}

pub fn active(state: State) -> Option(String) {
  state.active
}

pub fn is_open(state: State) -> Bool {
  state.open
}

pub fn open_menu(state: State) -> Option(String) {
  case state.open {
    True -> state.active
    False -> None
  }
}

pub type Event {
  FocusMenu(String)
  OpenMenu(String)
  HoverMenu(String)
  Close(layer.Reason)
  StepMenu(navigation.Move)
  ActivateKey
}

pub type Intent {
  NoIntent
  MenuFocused(String)
  MenuOpened(String)
  Closed(layer.Reason)
}

fn focus(id: String) {
  effect.focus(part.id(id, "trigger"))
}

fn select(state: State, target: Option(String), open: Bool) {
  case target, open {
    None, _ -> #(state, NoIntent, effect.none())
    Some(id), True -> #(State(target, True), MenuOpened(id), effect.none())
    Some(id), False -> #(State(target, False), MenuFocused(id), focus(id))
  }
}

pub fn update(
  state: State,
  event: Event,
  config: Config,
) -> #(State, Intent, effect.Effect(Event)) {
  let menus = config.menus
  case event {
    ActivateKey -> select(state, collection.reconcile(menus, None), False)
    StepMenu(move) -> {
      let current = collection.reconcile(menus, state.active)
      select(state, navigation.move(menus, current, move, True), state.open)
    }
    FocusMenu(id) | OpenMenu(id) | HoverMenu(id) ->
      case collection.is_enabled(menus, id), event {
        False, _ -> #(state, NoIntent, effect.none())
        True, HoverMenu(_) if !state.open -> #(state, NoIntent, effect.none())
        True, HoverMenu(_) ->
          case state.active == Some(id) {
            True -> #(state, NoIntent, effect.none())
            False -> select(state, Some(id), True)
          }
        True, FocusMenu(_) -> select(state, Some(id), False)
        True, _ -> select(state, Some(id), True)
      }
    Close(reason) ->
      case open_menu(state) {
        None -> #(state, NoIntent, effect.none())
        Some(id) -> {
          let fx = case reason {
            disclosure.OutsidePointer | disclosure.OutsideFocus -> effect.none()
            _ -> focus(id)
          }
          #(State(state.active, False), Closed(reason), fx)
        }
      }
  }
}

pub opaque type Parts(msg) {
  Parts(
    id: String,
    active: Option(String),
    open_menu: Option(String),
    send: fn(Event) -> msg,
  )
}

pub fn connect(
  state: State,
  config: Config,
  send: fn(Event) -> msg,
) -> Parts(msg) {
  let active = collection.reconcile(config.menus, state.active)
  let open = case active == state.active {
    True -> open_menu(state)
    False -> None
  }
  Parts(config.id, active, open, send)
}

pub fn bar(parts: Parts(msg)) -> part.Decorator(msg) {
  fn(node) {
    node
    |> glui.id(parts.id)
    |> glui.role("menubar")
    |> glui.orientation(glui.Horizontal)
    |> glui.roving(True)
  }
}

pub fn trigger(
  parts: Parts(msg),
  item: collection.Item,
) -> part.Decorator(msg) {
  let id = item.id
  let send = parts.send
  let open = parts.open_menu == Some(id)
  let index = case parts.active == Some(id) && !item.disabled {
    True -> 0
    False -> -1
  }
  let click = case open {
    True -> Close(disclosure.Trigger)
    False -> OpenMenu(id)
  }
  fn(node) {
    let node =
      node
      |> glui.id(part.id(id, "trigger"))
      |> glui.role("menuitem")
      |> glui.has_popup(glui.MenuPopup)
      |> glui.expanded(open)
      |> glui.controls([part.id(id, "content")])
      |> glui.disabled(item.disabled)
      |> glui.tab_index(index)
    case item.disabled {
      True -> node
      False ->
        node
        |> glui.listen("click", False, fn(_) { #(send(click), True) })
        |> glui.on("pointer_enter", fn(_) { send(HoverMenu(id)) })
        |> glui.listen_keys(
          ["ArrowLeft", "ArrowRight", "ArrowDown", "Home", "End", "Escape"],
          fn(key) {
            case key {
              "ArrowDown" -> #(send(OpenMenu(id)), True)
              "Escape" -> #(
                send(Close(disclosure.Escape)),
                parts.open_menu != None,
              )
              _ -> {
                let assert Some(move) =
                  navigation.key_to_move(key, glui.Horizontal, False)
                #(send(StepMenu(move)), True)
              }
            }
          },
        )
    }
  }
}
