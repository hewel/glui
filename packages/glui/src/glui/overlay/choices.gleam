import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import glui/components.{type Choice}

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
  let enabled = list.filter(options, fn(item) { !item.disabled })
  let ordered = case key {
    "ArrowUp" | "End" -> list.reverse(enabled)
    _ -> enabled
  }
  case ordered {
    [] -> None
    [first, ..] ->
      case key {
        "Home" | "End" -> Some(first.id)
        _ -> Some(next(ordered, current, first.id))
      }
  }
}

fn next(
  options: List(Choice(value)),
  current: Option(String),
  fallback: String,
) -> String {
  case options, current {
    [], _ -> fallback
    [first, second, ..], Some(id) if id == first.id -> second.id
    [_, ..rest], _ -> next(rest, current, fallback)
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
