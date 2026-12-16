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
    exit: presence.Exit,
    motion: glui.MotionPreference,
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
    presence.Immediate,
    glui.RespectSystem,
  )
}

pub type State =
  presence.State

pub type Event {
  Open
  Toggle
  Close(layer.Reason)
  ExitFinished(Int)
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
  let #(next, intent) = update_surface(state, event, config.exit)
  #(next, intent, effect.none())
}

@internal
pub fn update_surface(
  state: State,
  event: Event,
  exit: presence.Exit,
) -> #(State, Intent) {
  case is_open(state), event {
    _, ExitFinished(g) -> #(presence.finish_exit(state, g), NoIntent)
    True, Toggle -> update_surface(state, Close(disclosure.Trigger), exit)
    False, Open | False, Toggle -> #(
      presence.sync(state, True, exit: exit),
      Opened,
    )
    True, Close(reason) -> #(
      presence.sync(state, False, exit: exit),
      Closed(reason),
    )
    _, _ -> #(state, NoIntent)
  }
}

pub opaque type Parts(msg) {
  Parts(config: Config, presence: presence.State, send: fn(Event) -> msg)
}

pub fn connect(
  state: State,
  config: Config,
  send: fn(Event) -> msg,
) -> Parts(msg) {
  Parts(config, state, send)
}

pub fn parts_is_open(parts: Parts(msg)) -> Bool {
  is_open(parts.presence)
}

pub fn parts_mounted(parts: Parts(msg)) -> Bool {
  mounted(parts.presence)
}

pub fn parts_inert(parts: Parts(msg)) -> Bool {
  inert(parts.presence)
}

pub fn trigger(parts: Parts(msg)) -> part.Decorator(msg) {
  layer.dialog_trigger(parts.config.id, is_open(parts.presence), fn() {
    parts.send(Toggle)
  })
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
        inert(parts.presence),
      ),
      fn(reason) { parts.send(Close(reason)) },
    )
  fn(node) {
    node
    |> glui.role("dialog")
    |> root
    |> anchor.attach(anchor.Id(trigger), c.placement)
    |> presence.root(parts.presence, c.motion, fn(g) {
      parts.send(ExitFinished(g))
    })()
  }
}

pub fn close(parts: Parts(msg)) -> part.Decorator(msg) {
  fn(node) {
    glui.listen(node, "click", False, fn(_) {
      #(parts.send(Close(disclosure.Trigger)), True)
    })
  }
}
