import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import glui/effect
import glui/headless/collection

pub opaque type State {
  State(query: String, generation: Int)
}

pub type Config {
  Config(timeout_ms: Int)
}

pub fn config() -> Config {
  Config(500)
}

pub fn init() -> State {
  State("", 0)
}

pub fn query(state: State) -> String {
  state.query
}

pub fn reset(state: State) -> State {
  State("", state.generation + 1)
}

pub fn expire(state: State, generation: Int) -> State {
  case state.generation == generation {
    True -> reset(state)
    False -> state
  }
}

pub fn timeout_effect(
  config: Config,
  generation: Int,
  lift: fn(Int) -> msg,
) -> effect.Effect(msg) {
  effect.after(config.timeout_ms, lift(generation))
}

pub fn type_char(
  state: State,
  items: collection.Collection,
  current: Option(String),
  char: String,
) -> #(State, Option(String), Int) {
  let char = string.lowercase(string.trim(char))
  case char {
    "" -> #(state, None, state.generation)
    _ -> {
      let cycle = state.query == "" || state.query == char
      let prefix = case cycle {
        True -> char
        False -> state.query <> char
      }
      let next = State(prefix, state.generation + 1)
      let found = find(collection.items(items), current, prefix, cycle)
      #(next, found, next.generation)
    }
  }
}

fn find(
  items: List(collection.Item),
  current: Option(String),
  prefix: String,
  cycle: Bool,
) {
  let matches = fn(item: collection.Item) {
    !item.disabled
    && string.starts_with(string.lowercase(string.trim(item.label)), prefix)
  }
  let candidates = case current {
    None -> []
    Some(id) -> list.drop_while(items, fn(item) { item.id != id })
  }
  // Refining a prefix includes the current match; cycling starts after it.
  let start = case candidates, cycle {
    [_, ..rest], True -> rest
    _, _ -> candidates
  }
  case list.find(start, matches) {
    Ok(item) -> Some(item.id)
    Error(_) ->
      case list.find(items, matches) {
        Ok(item) -> Some(item.id)
        Error(_) -> None
      }
  }
}
