//// Lazy immutable iterators with reusable tails. Constructing or transforming
//// an iterator does not call its producer; consumption calls it one step at
//// a time.

import gleam/list
import gleam/option.{type Option, None, Some}

pub opaque type Iterator(a) {
  Iterator(fn() -> Step(a))
}

pub type Step(a) {
  Done
  Next(a, Iterator(a))
}

pub fn next(iterator: Iterator(a)) -> Step(a) {
  let Iterator(step) = iterator
  step()
}

pub fn unfold(
  initial: state,
  step: fn(state) -> Option(#(a, state)),
) -> Iterator(a) {
  Iterator(fn() {
    case step(initial) {
      None -> Done
      Some(#(value, state)) -> Next(value, unfold(state, step))
    }
  })
}

pub fn from_list(items: List(a)) -> Iterator(a) {
  unfold(items, fn(items) {
    case items {
      [] -> None
      [first, ..rest] -> Some(#(first, rest))
    }
  })
}

pub fn map(iterator: Iterator(a), transform: fn(a) -> b) -> Iterator(b) {
  Iterator(fn() {
    case next(iterator) {
      Done -> Done
      Next(value, rest) -> Next(transform(value), map(rest, transform))
    }
  })
}

pub fn filter(iterator: Iterator(a), keep: fn(a) -> Bool) -> Iterator(a) {
  Iterator(fn() { filter_step(iterator, keep) })
}

fn filter_step(iterator: Iterator(a), keep: fn(a) -> Bool) -> Step(a) {
  case next(iterator) {
    Done -> Done
    Next(value, rest) ->
      case keep(value) {
        True -> Next(value, filter(rest, keep))
        False -> filter_step(rest, keep)
      }
  }
}

pub fn take(iterator: Iterator(a), count: Int) -> Iterator(a) {
  Iterator(fn() {
    case count <= 0 {
      True -> Done
      False ->
        case next(iterator) {
          Done -> Done
          Next(value, rest) -> Next(value, take(rest, count - 1))
        }
    }
  })
}

pub fn fold(iterator: Iterator(a), initial: b, reduce: fn(b, a) -> b) -> b {
  case next(iterator) {
    Done -> initial
    Next(value, rest) -> fold(rest, reduce(initial, value), reduce)
  }
}

pub fn to_list(iterator: Iterator(a)) -> List(a) {
  fold(iterator, [], fn(items, value) { [value, ..items] })
  |> list.reverse
}
