import gleam/option.{None, Some}
import glui
import glui/anchor
import glui/effect
import glui/headless/collection
import glui/headless/dialog as h_dialog
import glui/headless/popover as h_popover
import glui/headless/select as h_select
import glui/headless/tooltip as h_tooltip
import glui/headless/ui
import glui/style as s
import glui_shadcn/button
import glui_shadcn/dialog
import glui_shadcn/layout
import glui_shadcn/popover
import glui_shadcn/select
import glui_shadcn/tooltip
import glui_shadcn/typography

pub type Model {
  Model(store: ui.State(String), selected: String, event: String)
}

pub type Msg {
  Ui(ui.Event(String))
  Recorded(String)
}

fn picker(selected) {
  let items =
    collection.from_items([
      collection.Item("a", "One", False),
      collection.Item("b", "Two", False),
    ])
  h_select.Config(
    ..h_select.config("pick", items, Some(selected)),
    placement: anchor.placement(anchor.Bottom) |> anchor.width(anchor.Match),
  )
}

fn resolve(selected, key) {
  case key {
    "pick" -> Some(ui.SelectConfig(picker(selected), None))
    "pop" -> Some(ui.PopoverConfig(h_popover.config(key), None))
    "modal" -> Some(ui.DialogConfig(h_dialog.config(key), None))
    _ -> None
  }
}

pub fn init() {
  let #(store, _, _) =
    ui.update(ui.init(), ui.Select("pick", h_select.Open), resolve("a", _))
  let #(store, _, _) =
    ui.update(store, ui.Tooltip(h_tooltip.GroupFocus("hint")), resolve("a", _))
  #(Model(store, "a", "initial"), effect.none())
}

pub fn update(model: Model, msg: Msg) {
  case msg {
    Recorded(data) -> #(Model(..model, event: data), effect.none())
    Ui(event) -> {
      let #(store, intent, fx) =
        ui.update(model.store, event, resolve(model.selected, _))
      let selected = case intent {
        ui.Selected("pick", id) -> id
        _ -> model.selected
      }
      #(Model(..model, store:, selected:), effect.map(fx, Ui))
    }
  }
}

fn card(model: Model) {
  let pick = ui.select(model.store, "pick", picker(model.selected), Ui)
  let tip = ui.tooltip(model.store, "hint", h_tooltip.config("hint"), Ui)
  layout.column([
    select.select(pick, "Choose") |> glui.style([s.w_px(180)]),
    tooltip.attach_with(
      tip,
      button.ghost("Help", Recorded("help")),
      typography.small("Hint"),
      tooltip.Styles([s.h_px(40)], []),
    ),
    layout.box([]) |> glui.style([s.w_px(1), s.h_px(300)]),
  ])
  |> glui.id("card")
  |> glui.on("pointer_down", Recorded)
  |> glui.style([s.scroll(), s.opacity(60), s.gap(0), s.w_px(180), s.h_px(80)])
}

fn details(model: Model) {
  ui.popover(model.store, "pop", h_popover.config("pop"), Ui)
}

fn confirm(model: Model) {
  ui.dialog(model.store, "modal", h_dialog.config("modal"), Ui)
}

fn confirmation(parts) {
  dialog.content(parts, [
    dialog.title(parts, "Confirm"),
    dialog.description(parts, "Review selection"),
    button.button("Review", Recorded("review")) |> glui.id("review"),
  ])
}

pub fn view(model: Model) {
  layout.stack([
    layout.column([card(model)])
      |> glui.style([
        s.absolute(),
        s.left(20),
        s.top(150),
        s.w_px(180),
        s.h_px(80),
        s.clip(),
      ]),
    layout.row([
      layout.box([popover.trigger(details(model), glui.button("Details"))]),
      layout.box([dialog.trigger(confirm(model), glui.button("Confirm"))]),
      typography.text(model.event) |> glui.id("event"),
      typography.text(model.selected) |> glui.id("selection"),
    ]),
    popover.content(details(model), [
      button.button("Inside", Recorded("inside")) |> glui.id("inside"),
    ]),
    confirmation(confirm(model)),
  ])
}
