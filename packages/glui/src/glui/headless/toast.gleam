import gleam/list
import gleam/option.{type Option, None, Some}
import glui
import glui/effect
import glui/headless/part

pub type Urgency {
  Polite
  Assertive
}

pub type Entry(data) {
  Entry(
    id: String,
    data: data,
    urgency: Urgency,
    duration_ms: Option(Int),
    paused: Bool,
  )
}

pub type Event(data) {
  Push(id: String, data: data, urgency: Urgency, duration_ms: Option(Int))
  Dismiss(id: String)
  DismissAll
  Pause(id: String)
  Resume(id: String)
  Expire(id: String, generation: Int)
}

type Slot(data) {
  Slot(entry: Entry(data), generation: Int)
}

pub opaque type State(data) {
  State(limit: Int, queue: List(Slot(data)), generation: Int)
}

pub fn init(max_visible: Int) -> State(data) {
  State(max_visible, [], 0)
}

pub fn entries(state: State(data)) -> List(Entry(data)) {
  list.map(state.queue, fn(slot) { slot.entry })
}

/// FIFO. Queued entries start their duration only when they become visible.
pub fn visible(state: State(data)) -> List(Entry(data)) {
  list.map(list.take(state.queue, state.limit), fn(slot) { slot.entry })
}

pub fn count(state: State(data)) -> Int {
  list.length(state.queue)
}

const scope = "toast-timers"

fn schedule(slot: Slot(data)) -> effect.Effect(Event(data)) {
  let id = slot.entry.id
  case slot.entry.duration_ms, slot.entry.paused {
    Some(ms), False ->
      effect.scope(
        scope,
        effect.named(id, effect.after(ms, Expire(id, slot.generation))),
      )
    _, _ -> effect.scope(scope, effect.cancel(id))
  }
}

pub fn update(
  state: State(data),
  event: Event(data),
) -> #(State(data), effect.Effect(Event(data))) {
  case event {
    DismissAll -> #(State(..state, queue: []), effect.cancel_scope(scope))
    Push(id, data, urgency, duration) -> {
      let slot =
        Slot(Entry(id, data, urgency, duration, False), state.generation + 1)
      let #(before, after) = split(state.queue, id)
      let rest = case after {
        [] -> []
        [_, ..rest] -> rest
      }
      replace(state, before, slot, rest)
    }
    Dismiss(id) | Expire(id, _) | Pause(id) | Resume(id) -> {
      let #(before, after) = split(state.queue, id)
      let queued = list.length(before) >= state.limit
      case after {
        [] -> #(state, effect.none())
        [slot, ..rest] ->
          case event {
            Expire(_, g)
              if g != slot.generation
              || slot.entry.paused
              || slot.entry.duration_ms == None
              || queued
            -> #(state, effect.none())
            Dismiss(_) | Expire(_, _) -> remove(state, before, slot, rest)
            Pause(_) if !slot.entry.paused ->
              replace(
                state,
                before,
                Slot(..slot, entry: Entry(..slot.entry, paused: True)),
                rest,
              )
            Resume(_) if slot.entry.paused ->
              replace(
                state,
                before,
                Slot(Entry(..slot.entry, paused: False), state.generation + 1),
                rest,
              )
            _ -> #(state, effect.none())
          }
      }
    }
  }
}

fn split(queue: List(Slot(data)), id: String) {
  list.split_while(queue, fn(slot) { slot.entry.id != id })
}

fn replace(
  state: State(data),
  before: List(Slot(data)),
  slot: Slot(data),
  rest: List(Slot(data)),
) {
  let fx = case list.length(before) < state.limit {
    True -> schedule(slot)
    False -> effect.none()
  }
  let generation = case slot.entry.paused {
    True -> state.generation
    False -> slot.generation
  }
  #(State(state.limit, list.append(before, [slot, ..rest]), generation), fx)
}

fn remove(
  state: State(data),
  before: List(Slot(data)),
  slot: Slot(data),
  rest: List(Slot(data)),
) {
  let queue = list.append(before, rest)
  let cancel = effect.scope(scope, effect.cancel(slot.entry.id))
  let fx = case list.length(before) < state.limit {
    False -> effect.none()
    True ->
      case list.drop(queue, state.limit - 1) {
        [promoted, ..] -> effect.batch([cancel, schedule(promoted)])
        [] -> cancel
      }
  }
  #(State(..state, queue: queue), fx)
}

pub fn region(id: String, label: String) -> part.Decorator(msg) {
  fn(node) {
    node
    |> glui.id(id)
    |> glui.role("region")
    |> glui.label(label)
    |> glui.a11y_live("polite")
  }
}

pub fn item(
  entry: Entry(data),
  on_pause: msg,
  on_resume: msg,
) -> part.Decorator(msg) {
  fn(node) {
    let #(role, live) = case entry.urgency {
      Polite -> #("status", "polite")
      Assertive -> #("alert", "assertive")
    }
    node
    |> glui.id(entry.id)
    |> glui.role(role)
    |> glui.a11y_live(live)
    |> glui.a11y_atomic(True)
    |> glui.on("pointer_enter", fn(_) { on_pause })
    |> glui.on("pointer_leave", fn(_) { on_resume })
    |> glui.on("focus", fn(_) { on_pause })
    |> glui.on("blur", fn(_) { on_resume })
  }
}
