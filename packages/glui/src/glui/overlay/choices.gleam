import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import glui/components.{type Choice}
import glui/headless/select

/// Filter by case-insensitive label substring, preserving the original order.
pub fn matching(
  options: List(Choice(value)),
  query: String,
) -> List(Choice(value)) {
  let query = query |> string.trim |> string.lowercase
  case query {
    "" -> options
    _ ->
      list.filter(options, fn(item) {
        string.contains(string.lowercase(item.label), query)
      })
  }
}

/// Move between enabled option IDs, wrapping at either end. Missing IDs start at
/// the first option in the direction of travel.
pub fn step(
  options: List(Choice(value)),
  current: Option(String),
  key: String,
) -> Option(String) {
  let enabled =
    select.enabled(options, fn(item) { item.disabled }, fn(item) { item.id })
  select.step(enabled, current, key)
}

pub type Lookup {
  Lookup(text: String, open: Bool, active: Option(String))
}

pub fn lookup(text: String, open: Bool) -> Lookup {
  Lookup(text, open, None)
}

pub fn close(state: Lookup) -> Lookup {
  case state.open {
    True -> lookup(state.text, False)
    False -> state
  }
}

/// Editable controls leave Space and closed Home/End to the text editor.
pub fn lookup_key(
  state: Lookup,
  options: List(Choice(value)),
  matches: List(Choice(value)),
  key: String,
) -> Option(#(Lookup, Bool)) {
  case key {
    "Home" | "End" if !state.open -> None
    "ArrowDown" | "ArrowUp" | "Home" | "End" -> {
      let next = case state.open {
        True -> matches
        False -> matching(options, state.text)
      }
      Some(#(Lookup(state.text, True, step(next, state.active, key)), True))
    }
    "Escape" if state.open -> Some(#(close(state), True))
    "Tab" | "Shift+Tab" if state.open -> Some(#(close(state), False))
    _ -> None
  }
}

/// Resolve an enabled option by its stable ID, regardless of its position.
pub fn enabled(
  options: List(Choice(value)),
  id: Option(String),
) -> Option(Choice(value)) {
  case id {
    None -> None
    Some(id) ->
      case list.find(options, fn(item) { item.id == id && !item.disabled }) {
        Ok(item) -> Some(item)
        Error(_) -> None
      }
  }
}
