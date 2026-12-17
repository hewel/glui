import gleam/list
import gleam/option.{Some}
import glui
import glui/headless/dialog as h_dialog
import glui/headless/disclosure
import glui/headless/popover as h_popover
import glui/headless/ui
import glui/style as s
import glui_shadcn/alert
import glui_shadcn/alert_dialog
import glui_shadcn/button
import glui_shadcn/dialog
import glui_shadcn/hover_card
import glui_shadcn/layout.{column, row}
import glui_shadcn/popover
import glui_shadcn/radio_group
import glui_shadcn/sheet
import glui_shadcn/toast
import glui_shadcn/tokens as t
import glui_shadcn/tooltip
import glui_shadcn/typography.{heading, muted, small}
import showcase/state.{
  Confirm, Data, Drawer, Forms, Help, Modal, Navigate, Overview, ShowNotice,
  Side, Tip, Ui,
}

fn strip(children) {
  row(children) |> glui.style([s.wrap(), s.gap(3)])
}

fn tip(store, id, title, section) {
  tooltip.text(
    ui.tooltip(store, Tip(id), state.tooltip_config(id), Ui),
    button.outline(title, Navigate(section)),
    "Go to " <> state.title(section),
  )
}

fn feedback(id, label, title, tone) {
  button.outline(label, state.notify(id, title, tone))
  |> glui.id("toast-" <> id)
}

fn help(store) {
  ui.popover(store, Help, state.popover_config("help"), Ui)
}

pub fn view(side, store) {
  let choices =
    list.map(
      [
        #("right", "Right"),
        #("left", "Left"),
        #("top", "Top"),
        #("bottom", "Bottom"),
      ],
      fn(pair) { radio_group.item(pair.0, pair.0, pair.1) },
    )
  let trigger =
    glui.button("Popover")
    |> glui.style([
      s.h(10),
      s.px(4),
      t.border(t.Input),
      t.rounded(t.RadiusMd),
      s.hover([t.bg(t.Accent)]),
      t.focus_visible(),
    ])
  column([
    heading(3, "Dialogs & popover"),
    strip([
      button.button("Open dialog", state.open(Modal))
        |> glui.id("dialog-trigger"),
      button.outline("Alert dialog", state.open(Confirm))
        |> glui.id("confirm-trigger"),
      popover.trigger(help(store), trigger),
      button.secondary("Show banner", ShowNotice)
        |> glui.id("showcase-notice-trigger"),
    ]),
    heading(3, "Sheet"),
    strip([
      radio_group.radio_group_with(
        "side",
        "Sheet side",
        choices,
        Some(side),
        False,
        Side,
        glui.Horizontal,
        False,
        radio_group.styles(),
      ),
      button.outline("Open sheet", state.open(Drawer))
        |> glui.id("sheet-trigger"),
    ]),
    heading(3, "Tooltips & hover card"),
    strip([
      tip(store, "overview-tip", "Overview", Overview),
      tip(store, "forms-tip", "Forms", Forms),
      tip(store, "data-tip", "Data", Data),
      hover_card.attach(
        ui.tooltip(store, Tip("profile"), state.tooltip_config("profile"), Ui),
        button.ghost("Keyboard shortcuts", state.open(state.Jump)),
        [small("Command dialog"), muted("Press Ctrl+K to jump to a section.")],
      ),
    ]),
    heading(3, "Toasts"),
    strip([
      feedback("info", "Info", "Preview available", toast.Info),
      feedback("success", "Success", "Changes saved", toast.Success),
      feedback("warning", "Warning", "Unsaved changes", toast.Warning),
      feedback(
        "error",
        "Destructive",
        "Could not save changes",
        toast.Destructive,
      ),
    ]),
    heading(3, "Alerts"),
    alert.simple(alert.Default, "Note", "Press Tab to move between controls."),
    alert.simple(alert.Info, "Information", "Keyboard shortcuts are available."),
    alert.simple(alert.Success, "Success", "All fields are valid."),
    alert.simple(alert.Warning, "Warning", "Two fields are incomplete."),
    alert.simple(alert.Destructive, "Error", "Enter a valid email address."),
  ])
  |> glui.style([s.gap(4)])
}

pub fn layers(store, side) {
  let parts = fn(control) {
    ui.dialog(store, control, state.dialog_config(control), Ui)
  }
  let modal = parts(Modal)
  let confirm = parts(Confirm)
  let drawer = parts(Drawer)
  let popover_parts = help(store)
  list.flatten([
    case h_dialog.parts_mounted(modal) {
      False -> []
      True -> [
        dialog.content(modal, [
          dialog.header([
            dialog.title(modal, "Example dialog"),
            dialog.description(
              modal,
              "Focus stays inside this dialog until you close it.",
            ),
          ]),
          dialog.footer([
            button.button("Done", state.close(Modal)) |> glui.id("dialog-done"),
          ]),
        ]),
      ]
    },
    case h_dialog.parts_mounted(confirm) {
      False -> []
      True -> [
        alert_dialog.content(confirm, [
          alert_dialog.header([
            alert_dialog.title(confirm, "Reset appearance?"),
            alert_dialog.description(
              confirm,
              "This restores light mode and standard contrast.",
            ),
          ]),
          alert_dialog.footer([
            alert_dialog.cancel(confirm, "Cancel") |> glui.id("confirm-cancel"),
            alert_dialog.action("Reset", state.Reset),
          ]),
        ]),
      ]
    },
    case h_dialog.parts_mounted(drawer) {
      False -> []
      True -> {
        let edge = case side {
          "top" -> sheet.Top
          "bottom" -> sheet.Bottom
          "left" -> sheet.Left
          _ -> sheet.Right
        }
        [
          sheet.content(drawer, edge, [
            sheet.header([
              sheet.title(drawer, "Example sheet"),
              sheet.description(
                drawer,
                "This panel opens from the " <> side <> " edge.",
              ),
            ]),
            sheet.footer([
              button.outline("Close", state.close(Drawer))
              |> glui.id("sheet-done"),
            ]),
          ]),
        ]
      }
    },
    case h_popover.parts_mounted(popover_parts) {
      False -> []
      True -> [
        popover.content(popover_parts, [
          small("Anchored popover"),
          muted("Click outside to dismiss."),
          button.outline(
            "Done",
            Ui(ui.Popover(Help, h_popover.Close(disclosure.Trigger))),
          )
            |> glui.id("help-done"),
        ])
        |> glui.label("Popover example"),
      ]
    },
  ])
}
