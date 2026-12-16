import glui
import glui/headless/part

pub type Phase {
  Absent
  Present
  Exiting
}

pub type Exit {
  Immediate
  AfterMotion
}

pub opaque type State {
  State(phase: Phase, generation: Int)
}

/// Generation zero displays initially open content without an entrance.
pub fn init(open: Bool) -> State {
  case open {
    True -> State(Present, 0)
    False -> State(Absent, 0)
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

pub fn generation(state: State) -> Int {
  state.generation
}

pub fn sync(state: State, open: Bool, exit policy: Exit) -> State {
  case state.phase, open, policy {
    Absent, True, _ | Exiting, True, _ -> State(Present, state.generation + 1)
    Present, False, Immediate -> State(Absent, state.generation + 1)
    Present, False, AfterMotion -> State(Exiting, state.generation + 1)
    _, _, _ -> state
  }
}

pub fn finish_exit(state: State, generation completed: Int) -> State {
  case state.phase == Exiting && completed == state.generation {
    True -> State(Absent, completed)
    False -> state
  }
}

/// Attach once to the mounted subtree containing all entering and exiting nodes.
pub fn root(
  state: State,
  preference preference: glui.MotionPreference,
  on_exit_complete complete: fn(Int) -> msg,
) -> part.Decorator(msg) {
  let binding = case state.phase {
    Exiting -> glui.Leaving(state.generation, preference, complete)
    _ -> glui.Shown(state.generation, preference)
  }
  fn(node) { node |> glui.inert(inert(state)) |> glui.lifecycle(binding) }
}
