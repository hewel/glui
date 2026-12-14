import gleam/option.{type Option, None, Some}
import glui/components.{type Choice}
import glui/headless/disclosure
import glui/overlay/choices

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
