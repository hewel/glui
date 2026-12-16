import gleam/option.{type Option, None, Some}
import glui
import glui/anchor
import glui/effect
import glui/headless/disclosure
import glui/headless/layer
import glui/headless/part
import glui/headless/presence

pub type Config {
  Config(
    id: String,
    parent_layer: Option(String),
    modality: layer.Modality,
    outside_pointer: layer.OutsidePointer,
    focus_policy: layer.FocusPolicy,
    placement: anchor.Placement,
    exit_ms: Int,
    reduced_motion: Bool,
  )
}

pub fn config(id: String) -> Config {
  Config(
    id,
    None,
    layer.NonModal,
    layer.Pass,
    layer.Restore,
    anchor.placement(anchor.Bottom),
    0,
    False,
  )
}

pub type State =
  presence.State

pub type Event {
  Open
  Toggle
  Close(layer.Reason)
  ExitFinished
}

pub type Intent {
  NoIntent
  Opened
  Closed(layer.Reason)
}

pub fn init(open: Bool) -> State {
  presence.init(open)
}

pub fn is_open(state: State) -> Bool {
  presence.phase(state) == presence.Present
}

pub fn mounted(state: State) -> Bool {
  presence.mounted(state)
}

pub fn inert(state: State) -> Bool {
  presence.inert(state)
}

pub fn update(
  state: State,
  event: Event,
  config: Config,
) -> #(State, Intent, effect.Effect(Event)) {
  update_surface(
    state,
    event,
    config.id,
    config.exit_ms,
    config.reduced_motion,
    ExitFinished,
  )
}

@internal
pub fn update_surface(
  state: State,
  event: Event,
  id: String,
  exit_ms: Int,
  reduced: Bool,
  finished: msg,
) -> #(State, Intent, effect.Effect(msg)) {
  let tag = part.id(id, "exit")
  case is_open(state), event {
    _, ExitFinished -> #(presence.finish_exit(state), NoIntent, effect.none())
    True, Toggle ->
      update_surface(
        state,
        Close(disclosure.Trigger),
        id,
        exit_ms,
        reduced,
        finished,
      )
    False, Open | False, Toggle -> {
      let cancel = case inert(state) {
        True -> effect.cancel(tag)
        False -> effect.none()
      }
      #(init(True), Opened, cancel)
    }
    True, Close(reason) -> {
      let next = presence.sync(state, False, reduced || exit_ms <= 0)
      let fx = case inert(next) {
        True -> presence.complete_after(exit_ms, reduced, tag, finished)
        False -> effect.none()
      }
      #(next, Closed(reason), fx)
    }
    _, _ -> #(state, NoIntent, effect.none())
  }
}

pub opaque type Parts(msg) {
  Parts(config: Config, open: Bool, inert: Bool, send: fn(Event) -> msg)
}

pub fn connect(
  state: State,
  config: Config,
  send: fn(Event) -> msg,
) -> Parts(msg) {
  Parts(config, is_open(state), inert(state), send)
}

pub fn parts_is_open(parts: Parts(msg)) -> Bool {
  parts.open
}

pub fn parts_mounted(parts: Parts(msg)) -> Bool {
  parts.open || parts.inert
}

pub fn parts_inert(parts: Parts(msg)) -> Bool {
  parts.inert
}

pub fn trigger(parts: Parts(msg)) -> part.Decorator(msg) {
  layer.dialog_trigger(parts.config.id, parts.open, fn() { parts.send(Toggle) })
}

pub fn content(parts: Parts(msg)) -> part.Decorator(msg) {
  let c = parts.config
  let trigger = part.id(c.id, "trigger")
  let root =
    layer.root(
      layer.Config(
        part.id(c.id, "content"),
        c.parent_layer,
        Some(trigger),
        c.modality,
        c.outside_pointer,
        c.focus_policy,
        parts.inert,
      ),
      fn(reason) { parts.send(Close(reason)) },
    )
  fn(node) {
    node
    |> glui.role("dialog")
    |> root
    |> anchor.attach(anchor.Id(trigger), c.placement)
  }
}

pub fn close(parts: Parts(msg)) -> part.Decorator(msg) {
  fn(node) {
    glui.listen(node, "click", False, fn(_) {
      #(parts.send(Close(disclosure.Trigger)), True)
    })
  }
}
