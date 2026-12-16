import gleam/option.{type Option, None, Some}
import glui
import glui/headless/disclosure
import glui/headless/part

pub type Reason =
  disclosure.Reason

pub type Modality {
  NonModal
  Modal
}

pub type OutsidePointer {
  Pass
  Block
  Ignore
}

pub type FocusPolicy {
  NoFocus
  Restore
  TrapRestore
}

pub type Config {
  Config(
    id: String,
    parent: Option(String),
    trigger: Option(String),
    modality: Modality,
    outside_pointer: OutsidePointer,
    focus_policy: FocusPolicy,
    inert: Bool,
  )
}

pub fn non_modal(id: String) -> Config {
  Config(id, None, None, NonModal, Pass, Restore, False)
}

pub fn modal(id: String) -> Config {
  Config(id, None, None, Modal, Block, TrapRestore, False)
}

pub fn root(
  config: Config,
  on_dismiss: fn(Reason) -> msg,
) -> part.Decorator(msg) {
  root_with_cancel(config, fn(reason) {
    #(on_dismiss(reason), reason == disclosure.Escape)
  })
}

/// The callback's flag prevents the runtime's default action, not message delivery.
pub fn root_with_cancel(
  config: Config,
  on_dismiss: fn(Reason) -> #(msg, Bool),
) -> part.Decorator(msg) {
  dismissible(config, True, True, on_dismiss)
}

@internal
pub fn dismissible(
  c: Config,
  outside: Bool,
  escape: Bool,
  dismiss: fn(Reason) -> #(msg, Bool),
) -> part.Decorator(msg) {
  fn(node) {
    let node =
      node
      |> glui.id(c.id)
      |> glui.attr("layer", case c.modality {
        NonModal -> "non_modal"
        Modal -> "modal"
      })
      |> optional("layer_parent", c.parent)
      |> optional("layer_trigger", c.trigger)
      |> glui.attr("outside_pointer", case c.outside_pointer {
        Pass -> "pass"
        Block -> "block"
        Ignore -> "ignore"
      })
      |> glui.attr("focus_policy", case c.focus_policy {
        NoFocus -> "none"
        Restore -> "restore"
        TrapRestore -> "trap_restore"
      })
      |> glui.inert(c.inert)
    let node = case outside {
      False -> node
      True ->
        node
        |> glui.listen("pointer_down_outside", False, fn(_) {
          dismiss(disclosure.OutsidePointer)
        })
        |> glui.listen("focus_outside", False, fn(_) {
          dismiss(disclosure.OutsideFocus)
        })
    }
    case escape {
      False -> node
      True ->
        glui.listen(node, "layer_escape", False, fn(_) {
          dismiss(disclosure.Escape)
        })
    }
  }
}

fn optional(node: glui.Node(msg), name: String, value: Option(String)) {
  case value {
    Some(id) -> glui.attr(node, name, id)
    None -> node
  }
}

@internal
pub fn dialog_trigger(
  id: String,
  open: Bool,
  click: fn() -> msg,
) -> part.Decorator(msg) {
  fn(node) {
    node
    |> glui.id(part.id(id, "trigger"))
    |> glui.expanded(open)
    |> glui.controls([part.id(id, "content")])
    |> glui.has_popup(glui.DialogPopup)
    |> glui.listen("click", False, fn(_) { #(click(), True) })
  }
}
