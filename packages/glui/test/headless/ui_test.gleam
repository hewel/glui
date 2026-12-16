import gleam/function.{identity}
import gleam/option.{None, Some}
import glui
import glui/effect
import glui/headless/accordion
import glui/headless/collection.{Item}
import glui/headless/combobox
import glui/headless/command
import glui/headless/dialog
import glui/headless/disclosure
import glui/headless/menu
import glui/headless/popover
import glui/headless/presence
import glui/headless/select
import glui/headless/tooltip
import glui/headless/ui

type Key {
  Settings
  Picker
  Actions
  Help
  Search
  Palette
  Sections
}

fn items() {
  collection.from_items([Item("a", "Apple", False), Item("b", "Berry", False)])
}

fn picker() {
  select.config("picker", items(), Some("b"))
}

fn actions() {
  menu.config("actions", [
    menu.action_item("save", "Save", False),
    menu.action_item("quit", "Quit", False),
  ])
}

fn resolve(key) {
  Some(case key {
    Settings -> ui.DialogConfig(dialog.alert_config("settings"), None)
    Picker -> ui.SelectConfig(picker(), Some(Settings))
    Actions -> ui.MenuConfig(actions(), None)
    Help -> ui.PopoverConfig(popover.config("help"), Some(Picker))
    Search ->
      ui.ComboboxConfig(
        combobox.config("search", items(), "", None),
        Some(Settings),
      )
    Palette -> ui.CommandConfig(command.config("palette", items(), ""))
    Sections -> ui.AccordionConfig(accordion.Multiple, ["a"])
  })
}

fn step(state, event) {
  ui.update(state, event, resolve)
}

pub fn run() {
  domains_and_siblings()
  ancestry()
  exits()
  tooltips()
  forget()
  rows()
  controlled_inputs()
  expansions()
  Nil
}

fn domains_and_siblings() {
  let assert #(editor, ui.Opened(Picker), _) =
    step(ui.init(), ui.Select(Picker, select.Open))
  let #(sidebar, _, _) = step(ui.init(), ui.Menu(Actions, menu.Open))
  assert ui.top_layer(editor) == Some(Picker)
  assert !ui.is_layer_open(sidebar, Picker)
  let assert #(editor, ui.Opened(Actions), _) =
    step(editor, ui.Menu(Actions, menu.Open))
  assert ui.open_layers(editor) == [Actions]
  assert !select.is_open(ui.select_state(editor, Picker))
  assert select.highlighted(ui.select_state(editor, Picker)) == None
  let #(editor, _, _) = step(editor, ui.Menu(Actions, menu.Toggle))
  assert ui.top_layer(editor) == None
  assert menu.is_open(ui.menu_state(sidebar, Actions))
}

fn nested() {
  let #(state, _, _) = step(ui.init(), ui.Dialog(Settings, dialog.Open))
  let #(state, _, _) = step(state, ui.Select(Picker, select.Open))
  assert ui.open_layers(state) == [Picker, Settings]
  assert ui.top_layer(state) == Some(Picker)
  assert dialog.is_open(ui.dialog_state(state, Settings))
  let #(state, _, _) = step(state, ui.Popover(Help, popover.Open))
  assert ui.open_layers(state) == [Help, Picker, Settings]
  state
}

fn ancestry() {
  let state = nested()
  let assert #(closed, ui.Closed(Settings, disclosure.Programmatic), _) =
    step(state, ui.Dialog(Settings, dialog.Close(disclosure.Programmatic)))
  assert ui.open_layers(closed) == []
  assert !select.is_open(ui.select_state(closed, Picker))
  assert !popover.is_open(ui.popover_state(closed, Help))
  let assert #(switched, ui.QueryChanged(Search, "ap"), _) =
    step(state, ui.Combobox(Search, combobox.InputChanged("ap")))
  assert ui.open_layers(switched) == [Search, Settings]
  assert !select.is_open(ui.select_state(switched, Picker))
  let #(closed, _, _) =
    step(switched, ui.CloseAllLayers(disclosure.OutsidePointer))
  assert ui.open_layers(closed) == []
  assert !dialog.is_open(ui.dialog_state(closed, Settings))
  assert !combobox.is_open(ui.combobox_state(closed, Search))
}

fn exits() {
  let animated = fn(key) {
    case key {
      Picker ->
        Some(ui.SelectConfig(
          select.Config(..picker(), exit: presence.AfterMotion),
          None,
        ))
      _ -> resolve(key)
    }
  }
  let #(state, _, _) =
    ui.update(ui.init(), ui.Select(Picker, select.Open), animated)
  let #(state, _, fx) = ui.update(state, ui.Menu(Actions, menu.Open), animated)
  assert fx != effect.none()
  assert select.inert(ui.select_state(state, Picker))
  let #(state, _, _) =
    ui.update(state, ui.Select(Picker, select.ExitFinished(2)), animated)
  assert !select.mounted(ui.select_state(state, Picker))
  assert ui.top_layer(state) == Some(Actions)
}

fn no_lookup(_key: Key) {
  panic as "tooltip events must not resolve a config"
}

fn tip(state, event) {
  let assert #(next, ui.NoIntent, _) =
    ui.update(state, ui.Tooltip(event), no_lookup)
  next
}

fn tooltips() {
  let state = ui.init_with_tooltip_timing(tooltip.Timing(400, 0, 200))
  let pending = tip(state, tooltip.Enter(Picker))
  assert ui.active_tooltip(pending) == None
  let shown = tip(pending, tooltip.GroupOpenTimer(Picker, 1))
  assert ui.tooltip_is_open(shown, Picker)
  let warm = tip(shown, tooltip.Leave(Picker, presence.Immediate))
  assert ui.active_tooltip(warm) == None
  let next = tip(warm, tooltip.Enter(Actions))
  assert ui.active_tooltip(next) == Some(Actions)
  assert tooltip.parts_is_open(ui.tooltip(
    next,
    Actions,
    tooltip.config("tip"),
    identity,
  ))
  let #(forgotten, _, fx) = ui.update(pending, ui.Forget(Picker), no_lookup)
  assert fx != effect.none()
  assert ui.active_tooltip(tip(forgotten, tooltip.GroupOpenTimer(Picker, 1)))
    == None
}

fn forget() {
  let removed = fn(key) {
    case key {
      Picker -> None
      _ -> resolve(key)
    }
  }
  let #(state, _, fx) = ui.update(nested(), ui.Forget(Picker), removed)
  assert fx == effect.cancel_scope("picker")
  assert ui.open_layers(state) == [Settings]
  assert ui.select_state(state, Picker) == select.init()
  assert !popover.is_open(ui.popover_state(state, Help))
  let unchanged = #(state, ui.NoIntent, effect.none())
  assert ui.update(state, ui.Select(Picker, select.Open), removed) == unchanged
  assert ui.update(state, ui.Select(Picker, select.ClearSearch(1)), removed)
    == unchanged
  assert step(state, ui.Menu(Settings, menu.Open)) == unchanged
}

fn click(node: glui.Node(msg)) -> msg {
  case node {
    glui.Handle(_, "click", False, handle) -> handle("").0
    glui.Decorated(child, _) | glui.Handle(child, _, _, _) -> click(child)
    _ -> panic as "missing click handler"
  }
}

fn rows() {
  let #(state, _, _) = step(ui.init(), ui.Select(Picker, select.Open))
  let parts = ui.select(state, Picker, picker(), identity)
  let assert [a, b] = select.rows(parts)
  assert b.selected && b.highlighted && !a.selected
  let event = click(a.decorator(glui.text("Apple")))
  let assert #(chosen, ui.Selected(Picker, "a"), _) = step(state, event)
  assert ui.top_layer(chosen) == None
  assert select.selected(ui.select(chosen, Picker, picker(), identity))
    == Some("b")
  let filtered =
    select.config("picker", collection.from_items([b.item]), Some("b"))
  let assert #(still_open, ui.NoIntent, _) =
    ui.update(state, event, fn(_) { Some(ui.SelectConfig(filtered, None)) })
  assert ui.top_layer(still_open) == Some(Picker)
  let #(state, _, _) = step(chosen, ui.Menu(Actions, menu.Open))
  let assert [save, quit] =
    menu.rows(ui.menu(state, Actions, actions(), identity))
  assert save.highlighted && !quit.highlighted
  let assert #(state, ui.Invoked(Actions, "quit"), _) =
    step(state, click(quit.decorator(glui.text("Quit"))))
  assert ui.top_layer(state) == None
}

fn controlled_inputs() {
  let assert #(state, ui.QueryChanged(Search, "app"), _) =
    step(ui.init(), ui.Combobox(Search, combobox.InputChanged("app")))
  let parts =
    ui.combobox(
      state,
      Search,
      combobox.config("search", items(), "live", None),
      identity,
    )
  assert combobox.parts_query(parts) == "live"
  let assert #(state, ui.Cleared(Search), _) =
    step(state, ui.Combobox(Search, combobox.Clear))
  assert ui.open_layers(state) == []
  let assert #(state, ui.QueryChanged(Palette, "berry"), _) =
    step(state, ui.Command(Palette, command.InputChanged("berry")))
  let #(state, _, _) = step(state, ui.Command(Palette, command.Highlight("b")))
  assert command.highlighted(ui.command_state(state, Palette)) == Some("b")
  let assert #(_, ui.Invoked(Palette, "b"), _) =
    step(state, ui.Command(Palette, command.Submit))
}

fn toggle(state, item, mode) {
  let parts =
    ui.accordion(
      state,
      Sections,
      "sections",
      items(),
      mode,
      glui.Vertical,
      ["a"],
      identity,
    )
  let event = click(accordion.trigger(parts, item)(glui.text(item.label)))
  ui.update(state, event, fn(_) { Some(ui.AccordionConfig(mode, ["a"])) })
}

fn expansions() {
  let a = Item("a", "Apple", False)
  let b = Item("b", "Berry", False)
  let assert #(state, ui.Expanded(Sections, ["a", "b"]), _) =
    toggle(ui.init(), b, accordion.Multiple)
  let assert #(state, ui.Expanded(Sections, ["b"]), _) =
    toggle(state, a, accordion.Multiple)
  assert ui.accordion_expanded(state, Sections, []) == ["b"]
  let #(state, _, _) = step(state, ui.Forget(Sections))
  assert ui.accordion_expanded(state, Sections, ["a"]) == ["a"]
  let assert #(state, ui.Expanded(Sections, ["b"]), _) =
    toggle(state, b, accordion.Single(False))
  let assert #(_, ui.Expanded(Sections, ["b"]), _) =
    toggle(state, b, accordion.Single(False))
}
