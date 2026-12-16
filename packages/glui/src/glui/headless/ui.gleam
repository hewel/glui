//// Keep a store per domain (for example editor_ui and sidebar_ui) in the
//// application model. Use a stable key per control and scope returned effects
//// per domain so independent tooltip groups never share named timers.
//// Project individual control state before building keyed row renderers.

import gleam/dict.{type Dict}
import gleam/list
import gleam/option.{type Option, None, Some}
import glui
import glui/effect
import glui/headless/accordion
import glui/headless/collection
import glui/headless/combobox
import glui/headless/command
import glui/headless/dialog
import glui/headless/disclosure
import glui/headless/layer
import glui/headless/menu
import glui/headless/popover
import glui/headless/select
import glui/headless/tooltip

pub opaque type State(key) {
  State(
    timing: tooltip.Timing,
    tooltips: tooltip.Group(key),
    controls: Dict(key, Control),
    layers: List(key),
  )
}

type Control {
  PopoverState(String, popover.State)
  DialogState(String, dialog.State)
  SelectState(String, select.State)
  MenuState(String, menu.State)
  ComboboxState(String, combobox.State)
  CommandState(command.State)
  ExpandedState(List(String))
}

pub type Event(key) {
  Tooltip(tooltip.GroupEvent(key))
  Popover(key, popover.Event)
  Dialog(key, dialog.Event)
  Accordion(key, accordion.Event)
  Select(key, select.Event)
  Menu(key, menu.Event)
  Combobox(key, combobox.Event)
  Command(key, command.Event)
  CloseAllLayers(layer.Reason)
  Forget(key)
}

pub type Config(key) {
  PopoverConfig(config: popover.Config, parent: Option(key))
  DialogConfig(config: dialog.Config, parent: Option(key))
  AccordionConfig(mode: accordion.Mode, initial: List(String))
  SelectConfig(config: select.Config, parent: Option(key))
  MenuConfig(config: menu.Config, parent: Option(key))
  ComboboxConfig(config: combobox.Config, parent: Option(key))
  CommandConfig(config: command.Config)
}

pub type Intent(key) {
  NoIntent
  Opened(key)
  Closed(key, layer.Reason)
  Selected(key, String)
  Invoked(key, String)
  QueryChanged(key, String)
  Cleared(key)
  Expanded(key, List(String))
}

pub fn init() -> State(key) {
  init_with_tooltip_timing(tooltip.timing())
}

pub fn init_with_tooltip_timing(timing: tooltip.Timing) -> State(key) {
  State(timing, tooltip.group(), dict.new(), [])
}

pub fn tooltip_is_open(state: State(key), key: key) -> Bool {
  tooltip.group_is_open(state.tooltips, key)
}

pub fn active_tooltip(state: State(key)) -> Option(key) {
  tooltip.active(state.tooltips)
}

/// Topmost layer first, followed by its ancestors.
pub fn open_layers(state: State(key)) -> List(key) {
  state.layers
}

pub fn top_layer(state: State(key)) -> Option(key) {
  case state.layers {
    [] -> None
    [key, ..] -> Some(key)
  }
}

pub fn is_layer_open(state: State(key), key: key) -> Bool {
  list.contains(state.layers, key)
}

pub fn select_state(state: State(key), key: key) -> select.State {
  case dict.get(state.controls, key) {
    Ok(SelectState(_, value)) -> value
    _ -> select.init()
  }
}

pub fn menu_state(state: State(key), key: key) -> menu.State {
  case dict.get(state.controls, key) {
    Ok(MenuState(_, value)) -> value
    _ -> menu.init()
  }
}

pub fn popover_state(state: State(key), key: key) -> popover.State {
  case dict.get(state.controls, key) {
    Ok(PopoverState(_, value)) -> value
    _ -> popover.init(False)
  }
}

pub fn dialog_state(state: State(key), key: key) -> dialog.State {
  case dict.get(state.controls, key) {
    Ok(DialogState(_, value)) -> value
    _ -> dialog.init(False)
  }
}

pub fn combobox_state(state: State(key), key: key) -> combobox.State {
  case dict.get(state.controls, key) {
    Ok(ComboboxState(_, value)) -> value
    _ -> combobox.init()
  }
}

pub fn command_state(state: State(key), key: key) -> command.State {
  case dict.get(state.controls, key) {
    Ok(CommandState(value)) -> value
    _ -> command.init()
  }
}

pub fn accordion_expanded(
  state: State(key),
  key: key,
  fallback: List(String),
) -> List(String) {
  case dict.get(state.controls, key) {
    Ok(ExpandedState(ids)) -> ids
    _ -> fallback
  }
}

type Resolve(key) =
  fn(key) -> Option(Config(key))

type Effects(key) =
  effect.Effect(Event(key))

/// Resolve against the current model, including current collections and values.
/// Only the initiating event emits an intent, not incidental layer dismissals.
pub fn update(
  state: State(key),
  event: Event(key),
  resolve: Resolve(key),
) -> #(State(key), Intent(key), Effects(key)) {
  case event {
    Tooltip(e) -> {
      let #(group, fx) = tooltip.update_group(state.tooltips, e, state.timing)
      #(State(..state, tooltips: group), NoIntent, effect.map(fx, Tooltip))
    }
    CloseAllLayers(reason) -> {
      let #(state, fx) = dismiss_above(state, None, reason, resolve)
      #(state, NoIntent, fx)
    }
    Forget(key) -> {
      let #(state, children) = remove_layer(state, key, resolve)
      let #(state, cancel) = discard(state, key)
      let #(group, fx) =
        tooltip.update_group(state.tooltips, tooltip.Forget(key), state.timing)
      #(
        State(..state, tooltips: group),
        NoIntent,
        combine(children, combine(cancel, effect.map(fx, Tooltip))),
      )
    }
    Accordion(key, e) ->
      case resolve(key) {
        Some(AccordionConfig(mode, initial)) -> {
          let ids = accordion_expanded(state, key, initial)
          let #(_, next) = accordion.update(accordion.init(ids), e, mode)
          #(
            put(state, key, ExpandedState(next)),
            Expanded(key, next),
            effect.none(),
          )
        }
        _ -> #(state, NoIntent, effect.none())
      }
    Command(key, e) ->
      case resolve(key) {
        Some(CommandConfig(c)) -> {
          let #(next, intent, fx) =
            command.update(command_state(state, key), e, c)
          let intent = case intent {
            command.NoIntent -> NoIntent
            command.QueryChanged(query) -> QueryChanged(key, query)
            command.Invoked(id) -> Invoked(key, id)
            command.Closed(reason) -> Closed(key, reason)
          }
          #(
            put(state, key, CommandState(next)),
            intent,
            effect.map(fx, Command(key, _)),
          )
        }
        _ -> #(state, NoIntent, effect.none())
      }
    Popover(key, _)
    | Dialog(key, _)
    | Select(key, _)
    | Menu(key, _)
    | Combobox(key, _) ->
      case resolve(key) {
        None -> #(state, NoIntent, effect.none())
        Some(config) -> update_layer(state, key, event, config, resolve)
      }
  }
}

fn put(state: State(key), key: key, control: Control) {
  State(..state, controls: dict.insert(state.controls, key, control))
}

fn combine(a: Effects(key), b: Effects(key)) {
  case a == effect.none(), b == effect.none() {
    True, _ -> b
    _, True -> a
    False, False -> effect.batch([a, b])
  }
}

fn discard(state: State(key), key: key) {
  let fx = case dict.get(state.controls, key) {
    Ok(PopoverState(id, _))
    | Ok(DialogState(id, _))
    | Ok(SelectState(id, _))
    | Ok(MenuState(id, _))
    | Ok(ComboboxState(id, _)) -> effect.cancel_scope(id)
    _ -> effect.none()
  }
  #(State(..state, controls: dict.delete(state.controls, key)), fx)
}

// The open stack is a single ancestry path. An exit can remain mounted in
// controls after its key leaves the logical stack.
fn remove_layer(state: State(key), key: key, resolve: Resolve(key)) {
  case is_layer_open(state, key) {
    False -> #(state, effect.none())
    True -> {
      let #(state, fx) =
        dismiss_above(state, Some(key), disclosure.Programmatic, resolve)
      let assert [_, ..rest] = state.layers
      #(State(..state, layers: rest), fx)
    }
  }
}

fn dismiss_above(
  state: State(key),
  keep: Option(key),
  reason: layer.Reason,
  resolve: Resolve(key),
) -> #(State(key), Effects(key)) {
  case state.layers {
    [] -> #(state, effect.none())
    [key, ..] if Some(key) == keep -> #(state, effect.none())
    [key, ..rest] -> {
      let state = State(..state, layers: rest)
      let #(state, fx) = case resolve(key) {
        None -> discard(state, key)
        Some(config) -> {
          // Explicit bulk dismissal must also close non-dismissible dialogs
          // and menus whose first Escape would only close a submenu.
          let assert Ok(control) = dict.get(state.controls, key)
          let event = case control {
            PopoverState(_, _) -> Popover(key, popover.Close(reason))
            DialogState(_, _) ->
              Dialog(key, dialog.Close(disclosure.Programmatic))
            SelectState(_, _) -> Select(key, select.Close(reason))
            MenuState(_, _) -> Menu(key, menu.Close(disclosure.Programmatic))
            ComboboxState(_, _) -> Combobox(key, combobox.Close(reason))
            _ -> panic as "Only layers can be stacked"
          }
          case reduce_layer(state, key, event, config) {
            Some(Change(control, _, False, _, fx)) -> #(
              put(state, key, control),
              fx,
            )
            _ -> discard(state, key)
          }
        }
      }
      let #(state, others) = dismiss_above(state, keep, reason, resolve)
      #(state, combine(fx, others))
    }
  }
}

type Change(key) {
  Change(Control, Option(key), Bool, Intent(key), Effects(key))
}

fn update_layer(state, key, event, config, resolve) {
  case reduce_layer(state, key, event, config) {
    None -> #(state, NoIntent, effect.none())
    Some(Change(control, parent, open, intent, fx)) -> {
      let state = put(state, key, control)
      // QueryChanged can open a combobox; Selected and Invoked can close a
      // layer. Use actual visibility rather than guessing from the intent.
      case open, is_layer_open(state, key) {
        True, False -> {
          let #(state, dismissed) =
            dismiss_above(state, parent, disclosure.Programmatic, resolve)
          #(
            State(..state, layers: [key, ..state.layers]),
            intent,
            combine(dismissed, fx),
          )
        }
        False, True -> {
          let #(state, dismissed) = remove_layer(state, key, resolve)
          #(state, intent, combine(dismissed, fx))
        }
        _, _ -> #(state, intent, fx)
      }
    }
  }
}

fn scoped(id, fx, lift) {
  case fx == effect.none() {
    True -> effect.none()
    False -> effect.scope(id, effect.map(fx, lift))
  }
}

fn reduce_layer(
  state: State(key),
  key: key,
  event: Event(key),
  config: Config(key),
) -> Option(Change(key)) {
  case event, config {
    Popover(_, e), PopoverConfig(c, parent) -> {
      let #(next, intent, fx) = popover.update(popover_state(state, key), e, c)
      let intent = case intent {
        popover.NoIntent -> NoIntent
        popover.Opened -> Opened(key)
        popover.Closed(reason) -> Closed(key, reason)
      }
      Some(Change(
        PopoverState(c.id, next),
        parent,
        popover.is_open(next),
        intent,
        scoped(c.id, fx, Popover(key, _)),
      ))
    }
    Dialog(_, e), DialogConfig(c, parent) -> {
      let #(next, intent, fx) = dialog.update(dialog_state(state, key), e, c)
      let intent = case intent {
        dialog.NoIntent -> NoIntent
        dialog.Opened -> Opened(key)
        dialog.Closed(reason) -> Closed(key, reason)
      }
      Some(Change(
        DialogState(c.id, next),
        parent,
        dialog.is_open(next),
        intent,
        scoped(c.id, fx, Dialog(key, _)),
      ))
    }
    Select(_, e), SelectConfig(c, parent) -> {
      let #(next, intent, fx) = select.update(select_state(state, key), e, c)
      let intent = case intent {
        select.NoIntent -> NoIntent
        select.Opened -> Opened(key)
        select.Closed(reason) -> Closed(key, reason)
        select.Selected(id) -> Selected(key, id)
      }
      Some(Change(
        SelectState(c.id, next),
        parent,
        select.is_open(next),
        intent,
        scoped(c.id, fx, Select(key, _)),
      ))
    }
    Menu(_, e), MenuConfig(c, parent) -> {
      let #(next, intent, fx) = menu.update(menu_state(state, key), e, c)
      let intent = case intent {
        menu.NoIntent | menu.SubmenuOpened(_) | menu.SubmenuClosed -> NoIntent
        menu.Opened -> Opened(key)
        menu.Closed(reason) -> Closed(key, reason)
        menu.Invoked(id) -> Invoked(key, id)
      }
      Some(Change(
        MenuState(c.id, next),
        parent,
        menu.is_open(next),
        intent,
        scoped(c.id, fx, Menu(key, _)),
      ))
    }
    Combobox(_, e), ComboboxConfig(c, parent) -> {
      let #(next, intent, fx) =
        combobox.update(combobox_state(state, key), e, c)
      let intent = case intent {
        combobox.NoIntent -> NoIntent
        combobox.Opened -> Opened(key)
        combobox.Closed(reason) -> Closed(key, reason)
        combobox.Selected(id) -> Selected(key, id)
        combobox.QueryChanged(query) -> QueryChanged(key, query)
        combobox.Cleared -> Cleared(key)
      }
      Some(Change(
        ComboboxState(c.id, next),
        parent,
        combobox.is_open(next),
        intent,
        scoped(c.id, fx, Combobox(key, _)),
      ))
    }
    _, _ -> None
  }
}

pub fn tooltip(
  state: State(key),
  key: key,
  config: tooltip.Config,
  send: fn(Event(key)) -> msg,
) -> tooltip.Parts(msg) {
  tooltip.connect_group(state.tooltips, key, config, fn(e) { send(Tooltip(e)) })
}

pub fn popover(
  state: State(key),
  key: key,
  config: popover.Config,
  send: fn(Event(key)) -> msg,
) -> popover.Parts(msg) {
  let value = popover_state(state, key)
  popover.connect(value, config, fn(e) { send(Popover(key, e)) })
}

pub fn dialog(
  state: State(key),
  key: key,
  config: dialog.Config,
  send: fn(Event(key)) -> msg,
) -> dialog.Parts(msg) {
  let value = dialog_state(state, key)
  dialog.connect(value, config, fn(e) { send(Dialog(key, e)) })
}

pub fn select(
  state: State(key),
  key: key,
  config: select.Config,
  send: fn(Event(key)) -> msg,
) -> select.Parts(msg) {
  let value = select_state(state, key)
  select.connect(value, config, fn(e) { send(Select(key, e)) })
}

pub fn menu(
  state: State(key),
  key: key,
  config: menu.Config,
  send: fn(Event(key)) -> msg,
) -> menu.Parts(msg) {
  let value = menu_state(state, key)
  menu.connect(value, config, fn(e) { send(Menu(key, e)) })
}

pub fn combobox(
  state: State(key),
  key: key,
  config: combobox.Config,
  send: fn(Event(key)) -> msg,
) -> combobox.Parts(msg) {
  let value = combobox_state(state, key)
  combobox.connect(value, config, fn(e) { send(Combobox(key, e)) })
}

pub fn command(
  state: State(key),
  key: key,
  config: command.Config,
  send: fn(Event(key)) -> msg,
) -> command.Parts(msg) {
  let value = command_state(state, key)
  command.connect(value, config, fn(e) { send(Command(key, e)) })
}

pub fn accordion(
  state: State(key),
  key: key,
  id: String,
  items: collection.Collection,
  mode: accordion.Mode,
  orientation: glui.Orientation,
  fallback: List(String),
  send: fn(Event(key)) -> msg,
) -> accordion.Parts(msg) {
  let ids = accordion_expanded(state, key, fallback)
  let dispatch = fn(e) { send(Accordion(key, e)) }
  accordion.connect(id, items, ids, mode, orientation, fn(next) {
    dispatch(expansion_event(ids, next))
  })
}

// A trigger appends one id, removes one id, or replaces the single open id.
// A non-collapsible single trigger may also report the same singleton.
fn expansion_event(
  before: List(String),
  after: List(String),
) -> accordion.Event {
  case before, after {
    _, [id] if before == after -> accordion.Open(id)
    [a, ..previous], [b, ..next] if a == b -> expansion_event(previous, next)
    [id, ..], [] -> accordion.Close(id)
    [], [id, ..] -> accordion.Open(id)
    [a, ..rest], [b, ..] ->
      case list.contains(rest, b) {
        True -> accordion.Close(a)
        False -> accordion.Open(b)
      }
    [], [] -> panic as "An accordion trigger must identify an item"
  }
}
