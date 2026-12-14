import gleam/list
import gleam/option.{type Option, None, Some}

pub fn enabled(
  items: List(item),
  disabled: fn(item) -> Bool,
  value: fn(item) -> a,
) -> List(a) {
  list.filter_map(items, fn(item) {
    case disabled(item) {
      True -> Error(Nil)
      False -> Ok(value(item))
    }
  })
}

/// Navigate enabled keys in display order. Keys may be values or stable IDs.
pub fn step(keys: List(a), current: Option(a), key: String) -> Option(a) {
  let ordered = case key {
    "ArrowLeft" | "ArrowUp" | "End" -> list.reverse(keys)
    _ -> keys
  }
  case ordered, key {
    [], _ -> None
    [first, ..], "Home" | [first, ..], "End" -> Some(first)
    [first, ..], _ -> Some(next(ordered, current, first))
  }
}

fn next(keys: List(a), current: Option(a), fallback: a) -> a {
  case keys, current {
    [], _ -> fallback
    [first, second, ..], Some(id) if id == first -> second
    [_, ..rest], _ -> next(rest, current, fallback)
  }
}

pub type State(value) {
  State(value: value, cursor: value, open: Bool)
}

pub fn init(value: a) -> State(a) {
  State(value, value, False)
}

pub fn open(state: State(a), enabled: List(a)) -> State(a) {
  case enabled {
    [] -> init(state.value)
    [first, ..] ->
      case list.contains(enabled, state.cursor) {
        True -> State(..state, open: True)
        False -> State(state.value, first, True)
      }
  }
}

pub fn toggle(state: State(a), enabled: List(a)) -> State(a) {
  case state.open {
    True -> init(state.value)
    False -> open(state, enabled)
  }
}

/// Tab closes without consuming traversal. Never commit a stale disabled cursor.
pub fn key(
  state: State(a),
  enabled: List(a),
  key: String,
) -> #(State(a), Bool) {
  case key {
    "Enter" | "Space" if state.open ->
      case list.contains(enabled, state.cursor) {
        True -> #(init(state.cursor), True)
        False -> #(init(state.value), True)
      }
    "Enter" | "Space" -> #(open(state, enabled), True)
    "Escape" if state.open -> #(init(state.value), True)
    "Tab" | "Shift+Tab" if state.open -> #(init(state.value), False)
    "ArrowDown" | "ArrowUp" | "Home" | "End" ->
      case step(enabled, Some(state.cursor), key) {
        Some(cursor) -> #(State(state.value, cursor, True), True)
        None -> #(init(state.value), False)
      }
    _ -> #(state, False)
  }
}
