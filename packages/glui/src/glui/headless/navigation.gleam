import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import glui
import glui/headless/collection

pub type Move {
  First
  Last
  Next
  Previous
  PageNext(Int)
  PagePrevious(Int)
}

pub fn move(
  items: collection.Collection,
  current: Option(String),
  step: Move,
  wrap: Bool,
) -> Option(String) {
  let ids = collection.enabled_ids(items)
  case ids {
    [] -> None
    [first, ..] ->
      case step {
        First -> Some(first)
        Last -> option.from_result(list.last(ids))
        Next -> relative(ids, current, 1, wrap)
        Previous -> relative(ids, current, -1, wrap)
        PageNext(n) -> relative(ids, current, int.max(1, n), wrap)
        PagePrevious(n) -> relative(ids, current, 0 - int.max(1, n), wrap)
      }
  }
}

fn relative(
  ids: List(String),
  current: Option(String),
  offset: Int,
  wrap: Bool,
) {
  let remaining = case current {
    None -> []
    Some(id) -> list.drop_while(ids, fn(value) { value != id })
  }
  case remaining {
    [] if offset < 0 -> option.from_result(list.last(ids))
    [] -> option.from_result(list.first(ids))
    _ -> {
      let count = list.length(ids)
      let target = count - list.length(remaining) + offset
      let index = case wrap {
        True -> { target % count + count } % count
        False -> int.clamp(target, 0, count - 1)
      }
      option.from_result(list.first(list.drop(ids, index)))
    }
  }
}

/// Keyboard page moves default to ten enabled items.
pub fn key_to_move(
  key: String,
  orientation: glui.Orientation,
  rtl: Bool,
) -> Option(Move) {
  case key, orientation, rtl {
    "Home", _, _ -> Some(First)
    "End", _, _ -> Some(Last)
    "PageUp", _, _ -> Some(PagePrevious(10))
    "PageDown", _, _ -> Some(PageNext(10))
    "ArrowUp", glui.Vertical, _
    | "ArrowLeft", glui.Horizontal, False
    | "ArrowRight", glui.Horizontal, True
    -> Some(Previous)
    "ArrowDown", glui.Vertical, _
    | "ArrowRight", glui.Horizontal, False
    | "ArrowLeft", glui.Horizontal, True
    -> Some(Next)
    _, _, _ -> None
  }
}
