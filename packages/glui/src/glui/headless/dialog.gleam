import gleam/option.{type Option, None, Some}
import glui
import glui/effect
import glui/headless/disclosure
import glui/headless/layer
import glui/headless/part
import glui/headless/popover
import glui/headless/presence

pub type Kind {
  ModalDialog
  AlertDialog
}

pub type Config {
  Config(
    id: String,
    kind: Kind,
    parent_layer: Option(String),
    dismiss_on_outside: Bool,
    dismiss_on_escape: Bool,
    exit: presence.Exit,
    motion: glui.MotionPreference,
  )
}

pub fn config(id: String) -> Config {
  Config(
    id,
    ModalDialog,
    None,
    True,
    True,
    presence.Immediate,
    glui.RespectSystem,
  )
}

pub fn alert_config(id: String) -> Config {
  Config(
    id,
    AlertDialog,
    None,
    False,
    False,
    presence.Immediate,
    glui.RespectSystem,
  )
}

pub type State =
  popover.State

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
  popover.init(open)
}

pub fn is_open(state: State) -> Bool {
  popover.is_open(state)
}

pub fn mounted(state: State) -> Bool {
  popover.mounted(state)
}

pub fn inert(state: State) -> Bool {
  popover.inert(state)
}

pub fn update(
  state: State,
  event: Event,
  config: Config,
) -> #(State, Intent, effect.Effect(Event)) {
  case event {
    Close(disclosure.Escape) if !config.dismiss_on_escape -> #(
      state,
      NoIntent,
      effect.none(),
    )
    Close(disclosure.OutsidePointer)
      | Close(disclosure.OutsideFocus)
      if !config.dismiss_on_outside
    -> #(state, NoIntent, effect.none())
    Open -> transition(state, popover.Open, config)
    Toggle -> transition(state, popover.Toggle, config)
    Close(reason) -> transition(state, popover.Close(reason), config)
    ExitFinished(g) -> transition(state, popover.ExitFinished(g), config)
  }
}

fn transition(state: State, action: popover.Event, config: Config) {
  let #(next, intent) = popover.update_surface(state, action, config.exit)
  let intent = case intent {
    popover.Opened -> Opened
    popover.Closed(reason) -> Closed(reason)
    popover.NoIntent -> NoIntent
  }
  #(next, intent, effect.none())
}

pub opaque type Parts(msg) {
  Parts(
    config: Config,
    presence: presence.State,
    finish: Option(fn(Int) -> msg),
    change: fn(Bool, layer.Reason) -> msg,
  )
}

pub fn connect(
  state: State,
  config: Config,
  send: fn(Event) -> msg,
) -> Parts(msg) {
  Parts(config, state, Some(fn(g) { send(ExitFinished(g)) }), fn(open, reason) {
    send(case open {
      True -> Open
      False -> Close(reason)
    })
  })
}

/// Use when the caller owns presence, including the pending exit generation.
pub fn connect_present(
  state: presence.State,
  config: Config,
  on_open_change change: fn(Bool, layer.Reason) -> msg,
  on_exit_complete finish: fn(Int) -> msg,
) -> Parts(msg) {
  Parts(config, state, Some(finish), change)
}

/// Boolean control unmounts immediately. Use connect_present for animated exits.
pub fn connect_controlled(
  open: Bool,
  config: Config,
  on_open_change: fn(Bool, layer.Reason) -> msg,
) -> Parts(msg) {
  Parts(config, init(open), None, on_open_change)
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
    parts.change(True, disclosure.Trigger)
  })
}

fn owner(parts: Parts(msg)) -> part.Decorator(msg) {
  case parts.finish {
    Some(finish) -> presence.root(parts.presence, parts.config.motion, finish)
    None -> fn(node) {
      glui.lifecycle(node, glui.Shown(0, parts.config.motion))
    }
  }
}

/// The outer surface owns motion; decorate the inner focus-trapping panel.
pub fn surface(
  parts: Parts(msg),
  render: fn(part.Decorator(msg)) -> glui.Node(msg),
) -> glui.Node(msg) {
  case parts_mounted(parts) {
    False -> glui.column([])
    True -> owner(parts)(render(panel(parts)))
  }
}

pub fn content(parts: Parts(msg)) -> part.Decorator(msg) {
  let decorate = panel(parts)
  let bind = owner(parts)
  fn(node) { node |> decorate |> bind }
}

fn panel(parts: Parts(msg)) -> part.Decorator(msg) {
  let c = parts.config
  let policy = case c.dismiss_on_outside {
    True -> layer.Block
    False -> layer.Ignore
  }
  let config =
    layer.Config(
      part.id(c.id, "content"),
      c.parent_layer,
      Some(part.id(c.id, "trigger")),
      layer.Modal,
      policy,
      layer.TrapRestore,
      inert(parts.presence),
    )
  let root =
    layer.dismissible(
      config,
      c.dismiss_on_outside,
      c.dismiss_on_escape,
      fn(reason) { #(parts.change(False, reason), reason == disclosure.Escape) },
    )
  fn(node) {
    node
    |> glui.role(case c.kind {
      ModalDialog -> "dialog"
      AlertDialog -> "alertdialog"
    })
    |> glui.labelled_by([part.id(c.id, "title")])
    |> glui.described_by([part.id(c.id, "description")])
    |> root
  }
}

pub fn title(parts: Parts(msg)) -> part.Decorator(msg) {
  fn(node) { glui.id(node, part.id(parts.config.id, "title")) }
}

pub fn description(parts: Parts(msg)) -> part.Decorator(msg) {
  fn(node) { glui.id(node, part.id(parts.config.id, "description")) }
}

pub fn close(parts: Parts(msg)) -> part.Decorator(msg) {
  fn(node) {
    glui.listen(node, "click", False, fn(_) {
      #(parts.change(False, disclosure.Trigger), True)
    })
  }
}
