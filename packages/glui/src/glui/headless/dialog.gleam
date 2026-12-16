import gleam/option.{type Option, None, Some}
import glui
import glui/effect
import glui/headless/disclosure
import glui/headless/layer
import glui/headless/part
import glui/headless/popover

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
    exit_ms: Int,
    reduced_motion: Bool,
  )
}

pub fn config(id: String) -> Config {
  Config(id, ModalDialog, None, True, True, 0, False)
}

pub fn alert_config(id: String) -> Config {
  Config(id, AlertDialog, None, False, False, 0, False)
}

pub type State =
  popover.State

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
    ExitFinished -> transition(state, popover.ExitFinished, config)
  }
}

fn transition(state: State, action: popover.Event, config: Config) {
  let #(next, intent, fx) =
    popover.update_surface(
      state,
      action,
      config.id,
      config.exit_ms,
      config.reduced_motion,
      ExitFinished,
    )
  let intent = case intent {
    popover.Opened -> Opened
    popover.Closed(reason) -> Closed(reason)
    popover.NoIntent -> NoIntent
  }
  #(next, intent, fx)
}

pub opaque type Parts(msg) {
  Parts(
    config: Config,
    open: Bool,
    inert: Bool,
    change: fn(Bool, layer.Reason) -> msg,
  )
}

pub fn connect(
  state: State,
  config: Config,
  send: fn(Event) -> msg,
) -> Parts(msg) {
  Parts(config, is_open(state), inert(state), fn(open, reason) {
    send(case open {
      True -> Open
      False -> Close(reason)
    })
  })
}

pub fn connect_controlled(
  open: Bool,
  config: Config,
  on_open_change: fn(Bool, layer.Reason) -> msg,
) -> Parts(msg) {
  Parts(config, open, False, on_open_change)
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
  layer.dialog_trigger(parts.config.id, parts.open, fn() {
    parts.change(True, disclosure.Trigger)
  })
}

pub fn content(parts: Parts(msg)) -> part.Decorator(msg) {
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
      parts.inert,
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
