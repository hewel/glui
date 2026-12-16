//// Scope returned effects per independent tooltip or provider with effect.scope.

import gleam/option.{type Option, None, Some}
import glui
import glui/anchor
import glui/effect
import glui/headless/part
import glui/headless/presence

pub type Timing {
  Timing(open_delay_ms: Int, close_delay_ms: Int, skip_delay_ms: Int)
}

pub fn timing() -> Timing {
  Timing(500, 150, 300)
}

pub type Event {
  PointerEnter
  PointerLeave
  Focus
  Blur
  Escape
  OpenTimer(Int)
  CloseTimer(Int)
  ExitFinished
}

pub opaque type State {
  State(
    hover: Bool,
    focus: Bool,
    dismissed: Bool,
    generation: Int,
    presence: presence.State,
  )
}

pub fn init() -> State {
  State(False, False, False, 0, presence.init(False))
}

pub fn is_open(state: State) -> Bool {
  presence.phase(state.presence) == presence.Present
}

pub fn mounted(state: State) -> Bool {
  presence.mounted(state.presence)
}

pub fn inert(state: State) -> Bool {
  presence.inert(state.presence)
}

const timer = "tooltip-delay"

/// Send ExitFinished when the exit completes, or enable reduced motion to unmount immediately.
pub fn update(
  state: State,
  event: Event,
  timing: Timing,
  reduced_motion: Bool,
) -> #(State, effect.Effect(Event)) {
  case event {
    ExitFinished -> #(
      State(..state, presence: presence.finish_exit(state.presence)),
      effect.none(),
    )
    OpenTimer(g) if g == state.generation && state.hover && !state.dismissed -> #(
      show(state),
      effect.none(),
    )
    CloseTimer(g) if g == state.generation && !state.hover && !state.focus -> #(
      hide(state, reduced_motion),
      effect.none(),
    )
    OpenTimer(_) | CloseTimer(_) -> #(state, effect.none())
    Escape -> {
      let dismissed = state.hover || state.focus
      let next =
        hide(
          State(..state, dismissed: dismissed, generation: state.generation + 1),
          reduced_motion,
        )
      #(next, effect.cancel(timer))
    }
    PointerEnter -> reconcile(state, True, state.focus, timing, reduced_motion)
    PointerLeave -> reconcile(state, False, state.focus, timing, reduced_motion)
    Focus -> reconcile(state, state.hover, True, timing, reduced_motion)
    Blur -> reconcile(state, state.hover, False, timing, reduced_motion)
  }
}

fn show(state: State) {
  State(..state, presence: presence.init(True))
}

fn hide(state: State, reduced: Bool) {
  State(..state, presence: presence.sync(state.presence, False, reduced))
}

fn reconcile(state: State, hover: Bool, focus: Bool, t: Timing, reduced: Bool) {
  let g = state.generation + 1
  let next =
    State(
      ..state,
      hover: hover,
      focus: focus,
      generation: g,
      dismissed: state.dismissed && { hover || focus },
    )
  case
    hover == state.hover && focus == state.focus,
    next.dismissed,
    hover || focus,
    is_open(state)
  {
    True, _, _, _ -> #(state, effect.none())
    _, True, _, _ -> #(next, effect.none())
    _, _, True, False if !focus && t.open_delay_ms > 0 -> #(
      next,
      effect.named(timer, effect.after(t.open_delay_ms, OpenTimer(g))),
    )
    _, _, True, _ -> #(show(next), effect.cancel(timer))
    _, _, False, True if t.close_delay_ms > 0 -> #(
      next,
      effect.named(timer, effect.after(t.close_delay_ms, CloseTimer(g))),
    )
    _, _, False, True -> #(hide(next, reduced), effect.none())
    _, _, False, False -> #(next, effect.cancel(timer))
  }
}

pub type GroupEvent(key) {
  Enter(key)
  Leave(key)
  GroupFocus(key)
  GroupBlur(key)
  GroupEscape(key)
  GroupOpenTimer(key, Int)
  GroupCloseTimer(key, Int)
  WarmupExpired(Int)
  Forget(key)
}

pub opaque type Group(key) {
  Group(owner: Option(key), state: State, warm: Option(Int))
}

pub fn group() -> Group(key) {
  Group(None, init(), None)
}

pub fn active(group: Group(key)) -> Option(key) {
  case is_open(group.state) {
    True -> group.owner
    False -> None
  }
}

pub fn group_is_open(group: Group(key), key: key) -> Bool {
  active(group) == Some(key)
}

const warmup = "tooltip-warmup"

pub fn update_group(
  group: Group(key),
  event: GroupEvent(key),
  timing: Timing,
) -> #(Group(key), effect.Effect(GroupEvent(key))) {
  case event {
    WarmupExpired(g) ->
      case group.warm == Some(g) {
        True -> #(Group(..group, warm: None), effect.none())
        False -> #(group, effect.none())
      }
    Forget(key) ->
      case group.owner == Some(key) {
        False -> #(group, effect.none())
        True -> {
          let empty = State(..init(), generation: group.state.generation + 1)
          #(
            Group(None, empty, None),
            effect.batch([effect.cancel(timer), effect.cancel(warmup)]),
          )
        }
      }
    Enter(key) -> step(group, key, PointerEnter, timing)
    Leave(key) -> step(group, key, PointerLeave, timing)
    GroupFocus(key) -> step(group, key, Focus, timing)
    GroupBlur(key) -> step(group, key, Blur, timing)
    GroupEscape(key) -> step(group, key, Escape, timing)
    GroupOpenTimer(key, g) -> step(group, key, OpenTimer(g), timing)
    GroupCloseTimer(key, g) -> step(group, key, CloseTimer(g), timing)
  }
}

fn step(group: Group(key), key: key, event: Event, t: Timing) {
  let same = group.owner == Some(key)
  case same || event == PointerEnter || event == Focus {
    False -> #(group, effect.none())
    True -> {
      let was_open = is_open(group.state)
      let state = case same {
        True -> group.state
        False -> State(..init(), generation: group.state.generation)
      }
      let timing = case
        group.warm != None || { was_open && t.skip_delay_ms > 0 }
      {
        True -> Timing(..t, open_delay_ms: 0)
        False -> t
      }
      let #(next, fx) = update(state, event, timing, True)
      let fx = effect.map(fx, fn(e) { keyed(key, e) })
      let updated = Group(Some(key), next, group.warm)
      case was_open, is_open(next), group.warm {
        True, False, _ if t.skip_delay_ms > 0 -> {
          let g = next.generation
          let expire =
            effect.named(
              warmup,
              effect.after(t.skip_delay_ms, WarmupExpired(g)),
            )
          #(Group(..updated, warm: Some(g)), effect.batch([fx, expire]))
        }
        _, True, Some(_) -> #(
          Group(..updated, warm: None),
          effect.batch([fx, effect.cancel(warmup)]),
        )
        _, _, _ -> #(updated, fx)
      }
    }
  }
}

fn keyed(key: key, event: Event) -> GroupEvent(key) {
  case event {
    PointerEnter -> Enter(key)
    PointerLeave -> Leave(key)
    Focus -> GroupFocus(key)
    Blur -> GroupBlur(key)
    Escape -> GroupEscape(key)
    OpenTimer(g) -> GroupOpenTimer(key, g)
    CloseTimer(g) -> GroupCloseTimer(key, g)
    ExitFinished -> Forget(key)
  }
}

pub type Config {
  Config(id: String, target: anchor.Target, placement: anchor.Placement)
}

pub fn config(id: String) -> Config {
  Config(id, anchor.Id(part.id(id, "trigger")), anchor.placement(anchor.Top))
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

pub fn connect_group(
  group: Group(key),
  key: key,
  config: Config,
  send: fn(GroupEvent(key)) -> msg,
) -> Parts(msg) {
  Parts(config, group_is_open(group, key), False, fn(e) { send(keyed(key, e)) })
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

fn hover(node: glui.Node(msg), parts: Parts(msg)) {
  node
  |> glui.on("pointer_enter", fn(_) { parts.send(PointerEnter) })
  |> glui.on("pointer_leave", fn(_) { parts.send(PointerLeave) })
}

pub fn trigger(parts: Parts(msg)) -> part.Decorator(msg) {
  fn(node) {
    let node =
      node
      |> glui.id(part.id(parts.config.id, "trigger"))
      |> hover(parts)
      |> glui.on("focus", fn(_) { parts.send(Focus) })
      |> glui.on("blur", fn(_) { parts.send(Blur) })
    case parts.open {
      False -> node
      True ->
        node
        |> glui.described_by([part.id(parts.config.id, "content")])
        |> glui.listen_keys(["Escape"], fn(_) { #(parts.send(Escape), True) })
    }
  }
}

pub fn content(parts: Parts(msg)) -> part.Decorator(msg) {
  fn(node) {
    node
    |> glui.id(part.id(parts.config.id, "content"))
    |> glui.role("tooltip")
    |> anchor.attach(parts.config.target, parts.config.placement)
    |> glui.inert(parts.inert)
    |> hover(parts)
  }
}
