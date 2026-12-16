import gleam/option.{type Option, None, Some}

pub type Reason {
  Escape
  OutsidePointer
  OutsideFocus
  Trigger
  Programmatic
}

pub type Event {
  Open
  Close(Reason)
  Toggle
}

pub opaque type State {
  State(open: Bool, last_reason: Option(Reason))
}

pub fn init(open: Bool) -> State {
  State(open, None)
}

pub fn is_open(state: State) -> Bool {
  state.open
}

/// The reason for the last close, cleared when the disclosure opens.
pub fn last_reason(state: State) -> Option(Reason) {
  state.last_reason
}

pub type Transition {
  Opened
  Closed(Reason)
  Unchanged
}

pub fn update(state: State, event: Event) -> #(State, Transition) {
  case state.open, event {
    False, Open | False, Toggle -> #(init(True), Opened)
    True, Toggle -> update(state, Close(Trigger))
    True, Close(reason) -> #(State(False, Some(reason)), Closed(reason))
    _, _ -> #(state, Unchanged)
  }
}
