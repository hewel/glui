import gleam/list
import gleam/option.{None, Some}
import gleam/string
import glui.{
  type Node, Attribute, Column, Decorated, Handle, Input, Keyed, Row, Styled,
  Text,
}
import glui/headless/collection.{Item}
import glui/headless/combobox as h_combobox
import glui/headless/command as h_command
import glui/headless/dialog as h_dialog
import glui/style as s
import glui_shadcn/combobox
import glui_shadcn/command
import glui_shadcn/tokens as t

pub fn run() {
  comboboxes()
  commands()
}

fn identity(value: a) -> a {
  value
}

fn base(node: Node(msg)) -> Node(msg) {
  case node {
    glui.WithLifecycle(child, _)
    | Decorated(child, _)
    | Handle(child, _, _, _)
    | Styled(child, _) -> base(child)
    _ -> node
  }
}

fn children(node: Node(msg)) -> List(Node(msg)) {
  case base(node) {
    Keyed(rows) -> list.map(rows, fn(row) { row.1() })
    Column(nodes) | Row(nodes) -> nodes
    _ -> panic as "Expected a container"
  }
}

fn attr(node: Node(msg), name: String) -> String {
  case node {
    Decorated(_, Attribute(key, value)) if key == name -> value
    glui.WithLifecycle(child, _)
    | Decorated(child, _)
    | Handle(child, _, _, _)
    | Styled(child, _) -> attr(child, name)
    _ -> panic as { "Missing attribute: " <> name }
  }
}

fn has_style(node: Node(msg), style: s.Style) -> Bool {
  case node {
    glui.WithLifecycle(child, _)
    | Decorated(child, _)
    | Handle(child, _, _, _) -> has_style(child, style)
    Styled(child, styles) ->
      list.contains(styles, style) || has_style(child, style)
    _ -> False
  }
}

fn click(node: Node(msg)) {
  case node {
    Handle(_, "click", _, send) -> send("")
    glui.WithLifecycle(child, _)
    | Decorated(child, _)
    | Handle(child, _, _, _)
    | Styled(child, _) -> click(child)
    _ -> panic as "Missing click handler"
  }
}

fn comboboxes() {
  let items =
    collection.from_items([Item("a", "Ada", False), Item("b", "Ben", False)])
  let config = h_combobox.config("person", items, "", Some("b"))
  let closed = h_combobox.connect(h_combobox.init(), config, identity)
  let assert [shell] = children(combobox.combobox(closed, "Name", "No people"))
  assert combobox.content(closed, [glui.text("hidden")]) == Column([])
  let assert [editor, trigger] = children(shell)
  let assert Input("", "Name", change, h_combobox.Submit) = base(editor)
  assert change("Ada") == h_combobox.InputChanged("Ada")
  assert attr(editor, "role") == "combobox"
  assert attr(editor, "a11y_controls") == h_combobox.content_id(closed)
  assert attr(editor, "a11y_expanded") == "false"
  let assert #(h_combobox.Toggle, True) = click(trigger)
  let #(state, _, _) =
    h_combobox.update(h_combobox.init(), h_combobox.Open, config)
  let parts = h_combobox.connect(state, config, identity)
  let assert [shell, panel] =
    children(combobox.combobox(parts, "Name", "No people"))
  let assert [editor, _] = children(shell)
  assert attr(shell, "id") == h_combobox.shell_id(parts)
  assert string.ends_with(attr(panel, "anchor"), "id:" <> attr(shell, "id"))
  assert attr(panel, "anchor_width") == "at_least"
  assert has_style(shell, s.w_percent(100))
  assert attr(panel, "role") == "listbox"
  assert attr(editor, "a11y_controls") == attr(panel, "id")
  assert has_style(panel, s.scroll())
  let assert [options] = children(panel)
  assert has_style(options, s.stretch())
  let assert [first, second] = children(options)
  assert attr(first, "role") == "option"
  assert attr(second, "role") == "option"
  assert attr(editor, "a11y_active_descendant") == attr(second, "id")
  assert click(first) == #(h_combobox.Choose("a"), True)
  let filtered =
    h_combobox.config("person", collection.from_items([]), "zzz", None)
  let empty = h_combobox.connect(state, filtered, identity)
  let assert [shell, panel] =
    children(combobox.combobox(empty, "Name", "No people"))
  let assert [_, clear, _] = children(shell)
  let assert [icon] = children(clear)
  assert attr(icon, "image") == "icon:close"
  assert click(clear) == #(h_combobox.Clear, True)
  let assert [_, toggle] =
    children(combobox.input_with(empty, "Name", False, combobox.styles()))
  assert click(toggle) == #(h_combobox.Toggle, True)
  let assert [message] = children(panel)
  assert children(message) == [Text("No people")]
}

type Msg {
  Command(h_command.Event)
  Dialog(h_dialog.Event)
}

fn commands() {
  let copy = Item("copy", "Copy", False)
  let items = collection.from_items([copy, Item("paste", "Paste", False)])
  let config = h_command.config("actions", items, "")
  let #(state, _, _) =
    h_command.update(h_command.init(), h_command.Highlight("paste"), config)
  let parts = h_command.connect(state, config, Command)
  let assert [bar, options] =
    children(command.command(parts, "Search", "No actions"))
  let assert [icon, editor] = children(bar)
  assert attr(icon, "image") == "icon:search"
  let assert Input("", "Search", change, Command(h_command.Submit)) =
    base(editor)
  assert change("pa") == Command(h_command.InputChanged("pa"))
  assert attr(options, "role") == "listbox"
  assert attr(editor, "a11y_controls") == attr(options, "id")
  let assert [rows] = children(options)
  assert has_style(rows, s.stretch())
  let assert [first, active] = children(rows)
  assert attr(editor, "a11y_active_descendant") == attr(active, "id")
  assert !has_style(first, t.bg(t.Accent))
  assert has_style(active, t.bg(t.Accent))
  assert click(active) == #(Command(h_command.Invoke("paste")), True)
  let group =
    command.group("edit", "Edit", [command.item(parts, copy, Some("Ctrl+C"))])
  let assert [heading, entry] = children(group)
  assert attr(group, "a11y_labelled_by") == attr(heading, "id")
  let assert [_, hint] = children(entry)
  assert base(hint) == Text("Ctrl+C")
  let filtered = h_command.config("actions", collection.from_items([]), "zzz")
  let empty = h_command.connect(state, filtered, Command)
  let assert [_, results] =
    children(command.command(empty, "Search", "No actions"))
  let assert [status] = children(results)
  assert attr(status, "role") == "status"
  assert children(status) == [Text("No actions")]
  let modal = fn(open) {
    let dialog =
      h_dialog.connect(h_dialog.init(open), h_dialog.config("palette"), Dialog)
    command.command_dialog(dialog, parts, "Actions", "Search", "No actions")
  }
  assert modal(False) == Column([])
  let assert [panel] = children(modal(True))
  assert attr(panel, "role") == "dialog"
  assert attr(panel, "layer") == "modal"
  let assert [header, palette, ..] = children(panel)
  let assert [title, ..] = children(header)
  assert base(title) == Text("Actions")
  assert attr(panel, "a11y_labelled_by") == attr(title, "id")
  let assert [bar, results] = children(palette)
  let assert [_, editor] = children(bar)
  assert attr(editor, "a11y_controls") == attr(results, "id")
  assert attr(results, "role") == "listbox"
}
