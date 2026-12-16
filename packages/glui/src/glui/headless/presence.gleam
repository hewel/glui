import glui/effect

pub type Phase {
  Absent
  Present
  Exiting
}

pub opaque type State {
  State(phase: Phase)
}

pub fn init(open: Bool) -> State {
  case open {
    True -> State(Present)
    False -> State(Absent)
  }
}

pub fn phase(state: State) -> Phase {
  state.phase
}

pub fn mounted(state: State) -> Bool {
  state.phase != Absent
}

pub fn inert(state: State) -> Bool {
  state.phase == Exiting
}

pub fn sync(state: State, open: Bool, reduced_motion: Bool) -> State {
  case open, reduced_motion, state.phase {
    True, _, _ -> State(Present)
    False, True, _ -> State(Absent)
    False, False, Present -> State(Exiting)
    _, _, _ -> state
  }
}

pub fn finish_exit(state: State) -> State {
  case state.phase {
    Exiting -> State(Absent)
    _ -> state
  }
}

pub fn complete_after(
  duration_ms: Int,
  reduced_motion: Bool,
  tag: String,
  msg: msg,
) -> effect.Effect(msg) {
  case duration_ms > 0 && !reduced_motion {
    True -> effect.named(tag, effect.after(duration_ms, msg))
    False -> effect.send(msg)
  }
}
