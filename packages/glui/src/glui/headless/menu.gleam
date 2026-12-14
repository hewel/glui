import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import glui/components.{type Choice}
import glui/headless/disclosure
import glui/headless/select
import glui/overlay/choices
import glui/window

pub type Action(value) {
  Focus(String)
  Activate(value)
  Dismiss
  Ignore
}

/// IDs are local to the menu, independent of any view's focus-ID prefix.
pub fn key(
  items: List(Choice(a)),
  current: Option(String),
  key: String,
) -> Action(a) {
  case key {
    "ArrowUp" | "ArrowDown" | "Home" | "End" ->
      case choices.step(items, current, key) {
        Some(id) -> Focus(id)
        None -> Ignore
      }
    "Enter" | "Space" ->
      case choices.enabled(items, current) {
        Some(item) -> Activate(item.value)
        None -> Ignore
      }
    _ ->
      case disclosure.transition(disclosure.Menu, True, disclosure.Key(key)) {
        False -> Dismiss
        True -> Ignore
      }
  }
}

/// Keep the highlighted action by ID so reordering items cannot change its meaning.
pub type MenuBarState {
  MenuBarState(
    id: String,
    return_id: String,
    active: Option(Int),
    open: Bool,
    highlighted: Option(String),
  )
}

pub type MenuBarUpdate {
  MenuBarUpdate(state: MenuBarState, action: Action(String))
}

pub fn menu_bar(id: String, return_id: String) -> MenuBarState {
  MenuBarState(id, return_id, None, False, None)
}

pub fn trigger_id(state: MenuBarState, index: Int) -> String {
  state.id <> "-trigger-" <> int.to_string(index)
}

pub fn item_id(state: MenuBarState, id: String) -> String {
  state.id <> "-item-" <> id
}

pub fn close_bar(state: MenuBarState, action: Action(String)) -> MenuBarUpdate {
  MenuBarUpdate(menu_bar(state.id, state.return_id), action)
}

fn select_menu(
  state: MenuBarState,
  index: Int,
  open: Bool,
  item: Option(String),
) {
  let target = case item {
    Some(id) -> item_id(state, id)
    None -> trigger_id(state, index)
  }
  MenuBarUpdate(
    MenuBarState(..state, active: Some(index), open: open, highlighted: item),
    Focus(target),
  )
}

fn enabled(items: List(window.MenuItem)) {
  select.enabled(items, fn(item) { !item.enabled }, fn(item) { item.id })
}

pub fn open_menu(
  state: MenuBarState,
  index: Int,
  section: window.Menu,
) -> MenuBarUpdate {
  select_menu(
    state,
    index,
    True,
    select.step(enabled(section.items), None, "Home"),
  )
}

pub fn menu_bar_hover(
  state: MenuBarState,
  index: Int,
  section: window.Menu,
) -> MenuBarUpdate {
  case state.open && state.active != Some(index) {
    True -> open_menu(state, index, section)
    False -> MenuBarUpdate(state, Ignore)
  }
}

pub fn activate_key(key: String) -> Bool {
  key == "F10" || key == "Alt"
}

/// Pass F10/Alt from `subscription.keys` here. The mounted bar handles subsequent keys.
pub fn menu_bar_key(
  state: MenuBarState,
  menus: List(window.Menu),
  key: String,
) -> MenuBarUpdate {
  let ignore = MenuBarUpdate(state, Ignore)
  case menus, state.active, key {
    [], _, _ -> ignore
    _, None, "F10" | _, None, "Alt" -> select_menu(state, 0, False, None)
    _, None, _ -> ignore
    _, _, "Escape"
    | _, _, "F10"
    | _, _, "Alt"
    | _, _, "Tab"
    | _, _, "Shift+Tab"
    -> close_bar(state, Dismiss)
    _, Some(index), _ -> {
      let next = case key {
        "ArrowLeft" -> { index + list.length(menus) - 1 } % list.length(menus)
        "ArrowRight" -> { index + 1 } % list.length(menus)
        _ -> index
      }
      case list.drop(menus, next) {
        [] -> close_bar(state, Dismiss)
        [section, ..] ->
          case key {
            "ArrowLeft" | "ArrowRight" ->
              case state.open {
                True -> open_menu(state, next, section)
                False -> select_menu(state, next, False, None)
              }
            "Home" | "End" | "ArrowDown" | "ArrowUp" ->
              select_menu(
                state,
                next,
                True,
                select.step(enabled(section.items), state.highlighted, key),
              )
            "Enter" | "Space" if !state.open -> open_menu(state, next, section)
            "Enter" | "Space" ->
              case state.highlighted {
                Some(id) ->
                  case list.contains(enabled(section.items), id) {
                    True -> close_bar(state, Activate(id))
                    False -> ignore
                  }
                None -> ignore
              }
            _ -> ignore
          }
      }
    }
  }
}
