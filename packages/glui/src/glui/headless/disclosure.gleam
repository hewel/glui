pub opaque type TooltipState {
  TooltipState(hovered: Bool, focused: Bool, dismissed: Bool)
}

pub fn tooltip_state() -> TooltipState {
  TooltipState(False, False, False)
}

pub fn visible(state: TooltipState) -> Bool {
  !state.dismissed && { state.hovered || state.focused }
}

pub type Trigger {
  Hover(Bool)
  Focus(Bool)
  Dismiss
}

pub fn tooltip(state: TooltipState, event: Trigger) -> TooltipState {
  case event {
    Hover(inside) ->
      TooltipState(
        ..state,
        hovered: inside,
        dismissed: state.dismissed && !inside,
      )
    Focus(focused) ->
      TooltipState(
        ..state,
        focused: focused,
        dismissed: state.dismissed && !focused,
      )
    Dismiss -> TooltipState(..state, dismissed: True)
  }
}

pub type Surface {
  Tooltip
  Popover
  Menu
  Modal
}

pub fn role(surface: Surface) -> String {
  case surface {
    Tooltip -> "tooltip"
    Popover | Modal -> "dialog"
    Menu -> "menu"
  }
}

pub fn expanded(open: Bool) -> String {
  case open {
    True -> "true"
    False -> "false"
  }
}

pub type Event {
  Open
  Close
  Toggle
  Key(String)
}

/// The owner decides whether to accept a requested close.
pub fn transition(surface: Surface, open: Bool, event: Event) -> Bool {
  case event {
    Open -> True
    Close | Key("Escape") -> False
    Toggle -> !open
    Key("Tab") | Key("Shift+Tab") if surface == Menu -> False
    Key(_) -> open
  }
}
