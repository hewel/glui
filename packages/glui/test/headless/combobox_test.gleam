import gleam/function.{identity}
import gleam/list
import gleam/option.{None, Some}
import gleam/string
import glui
import glui/effect
import glui/headless/collection.{Item}
import glui/headless/combobox as box
import glui/headless/command as cmd
import glui/headless/disclosure as d
import glui/headless/navigation as nav
import glui/headless/presence

pub fn run() {
  let a = Item("a", "Apple", False)
  let x = Item("x", "Pineapple", True)
  let b = Item("b", "Berry", False)
  let items = [a, x, b]
  assert collection.items(box.filter_items(items, "  pPl ")) == [a, x]
  let all = box.filter_items(items, "  ")
  assert collection.items(all) == items
  let c = box.config("fruit", all, "", Some("b"))
  editing(c, a, x, b)
  popup(c)
  keyboard(c)
  palette(cmd.config("actions", all, ""), a, x)
}

fn attr(node: glui.Node(msg), key: String) {
  case node {
    glui.Decorated(_, glui.Attribute(name, value)) if name == key -> Some(value)
    glui.WithLifecycle(child, _)
    | glui.Decorated(child, _)
    | glui.Handle(child, _, _, _) -> attr(child, key)
    _ -> None
  }
}

fn fire(node: glui.Node(msg), event: String, data: String) {
  case node {
    glui.Handle(child, name, False, handle) -> {
      let matches = case string.split(name, ":") {
        ["key_down", chords] ->
          event == "key_down" && list.contains(string.split(chords, "|"), data)
        _ -> name == event
      }
      case matches {
        True -> Some(handle(data))
        False -> fire(child, event, data)
      }
    }
    glui.Decorated(child, _) -> fire(child, event, data)
    _ -> None
  }
}

fn editor(node: glui.Node(msg)) {
  case node {
    glui.Decorated(child, _) | glui.Handle(child, _, _, _) -> editor(child)
    _ -> node
  }
}

fn editing(c: box.Config, a, x, b) {
  let closed = box.input_node(box.connect(box.init(), c, identity), "Find")
  let assert glui.Input("", "Find", change, box.Submit) = editor(closed)
  assert attr(closed, "a11y_active_descendant") == None
  assert box.update(box.init(), box.Submit, c).1 == box.NoIntent
  let assert #(state, box.QueryChanged("ap"), _) =
    box.update(box.init(), change("ap"), c)
  assert box.is_open(state) && box.highlighted(state) == Some("a")
  let reordered =
    box.Config(..c, items: collection.from_items([b, x, a]), query: "ap")
  let p = box.connect(state, reordered, identity)
  assert box.parts_query(p) == "ap" && box.parts_selected(p) == Some("b")
  let input = box.input_node(p, "Find")
  assert attr(input, "role") == Some("combobox")
  assert attr(input, "a11y_controls") == Some(box.content_id(p))
  assert attr(input, "a11y_active_descendant") == Some(box.item_id(p, "a"))
  let assert [first, disabled, last] = box.rows(p)
  assert first.selected
    && !first.highlighted
    && last.highlighted
    && !last.selected
  assert fire(disabled.decorator(glui.text("")), "click", "") == None
  let row = last.decorator(glui.text(""))
  assert attr(row, "a11y_pos_in_set") == Some("3")
  assert fire(row, "pointer_enter", "") == Some(#(box.Highlight("a"), False))
  let assert Some(#(choose, True)) = fire(row, "click", "")
  assert box.update(state, choose, c).1 == box.Selected("a")
  let filtered = box.Config(..c, items: collection.from_items([x, b]))
  let p = box.connect(state, filtered, identity)
  assert attr(box.input_node(p, ""), "a11y_active_descendant")
    == Some(box.item_id(p, "b"))
  assert box.update(state, box.Submit, filtered).1 == box.Selected("b")
  list.each(["x", "missing"], fn(id) {
    assert box.update(state, box.Choose(id), c).1 == box.NoIntent
  })
  list.each([[], [Item(..a, disabled: True)]], fn(items) {
    let no_match = box.Config(..c, items: collection.from_items(items))
    let assert #(next, box.NoIntent, _) =
      box.update(state, box.Submit, no_match)
    assert box.is_open(next) && box.highlighted(next) == None
    assert box.is_empty(box.connect(next, no_match, identity))
      == { items == [] }
  })
  let assert #(cleared, box.Cleared, _) = box.update(state, box.Clear, c)
  assert !box.is_open(cleared) && box.highlighted(cleared) == None
}

fn popup(c: box.Config) {
  let #(state, _, _) = box.update(box.init(), box.Open, c)
  let p = box.connect(state, c, identity)
  let input = box.input_node(p, "Find")
  let content = box.content(p)(glui.column([]))
  assert attr(content, "anchor_width") == Some("at_least")
  assert attr(content, "anchor")
    == Some("bottom,start,8,8,true,true,id:" <> box.input_id(p))
  assert attr(content, "layer_trigger") == attr(input, "id")

  let trigger = box.trigger(p)(glui.button("Open"))
  let shell = box.shell(p)(glui.row([input, trigger]))
  assert box.shell_id(p) == "fruit-shell"
  assert attr(shell, "id") == Some(box.shell_id(p))
  let popup = box.content_for(p, box.shell_id(p))(glui.column([]))
  assert attr(popup, "anchor")
    == Some("bottom,start,8,8,true,true,id:" <> box.shell_id(p))
  assert attr(popup, "layer_trigger") == attr(shell, "id")
  assert attr(popup, "a11y_labelled_by") == Some(box.input_id(p))
}

fn keyboard(c: box.Config) {
  let c = box.Config(..c, exit: presence.AfterMotion, open_on_focus: True)
  let closed = box.input_node(box.connect(box.init(), c, identity), "")
  let assert Some(#(focus, False)) = fire(closed, "focus", "")
  assert box.update(box.init(), focus, c).1 == box.Opened
  let assert Some(#(down, True)) = fire(closed, "key_down", "ArrowDown")
  let assert #(state, box.Opened, _) = box.update(box.init(), down, c)
  let #(state, _, fx) = box.update(state, down, c)
  assert box.highlighted(state) == Some("b")
  assert fx == effect.scroll_into_view("fruit-item-b")
  let input = box.input_node(box.connect(state, c, identity), "")
  list.each(
    ["Space", " ", "Backspace", "ArrowLeft", "ArrowRight", "Home", "End"],
    fn(key) {
      assert fire(input, "key_down", key) == None
    },
  )
  list.each(["Tab", "Shift+Tab"], fn(key) {
    let assert Some(#(event, False)) = fire(input, "key_down", key)
    let assert #(next, box.Closed(d.OutsideFocus), _) =
      box.update(state, event, c)
    assert !box.is_open(next)
  })
  let assert Some(#(submit, True)) = fire(input, "key_down", "Enter")
  let assert #(chosen, box.Selected("b"), _) = box.update(state, submit, c)
  assert !box.is_open(chosen)
  let assert Some(#(escape, True)) = fire(input, "key_down", "Escape")
  let assert #(leaving, box.Closed(d.Escape), fx) = box.update(state, escape, c)
  assert fx == effect.none()
  let p = box.connect(leaving, c, identity)
  assert !box.parts_is_open(p) && box.parts_mounted(p) && box.parts_inert(p)
  let content = box.content(p)(glui.column([]))
  assert attr(content, "layer_trigger") == Some(box.input_id(p))
  assert attr(content, "inert") == Some("true")
  assert !box.mounted(box.update(leaving, box.ExitFinished(2), c).0)
  let reopened = box.update(leaving, box.InputChanged("z"), c).0
  assert box.is_open(box.update(reopened, box.ExitFinished(2), c).0)
  let second = box.update(reopened, escape, c).0
  assert box.inert(box.update(second, box.ExitFinished(2), c).0)
  assert !box.mounted(box.update(second, box.ExitFinished(4), c).0)
}

fn palette(c: cmd.Config, a, x) {
  let p = cmd.connect(cmd.init(), c, identity)
  let input = cmd.input_node(p, "Search")
  let assert glui.Input("", "Search", change, cmd.Submit) = editor(input)
  let assert #(state, cmd.QueryChanged("a"), _) =
    cmd.update(cmd.init(), change("a"), c)
  assert attr(input, "a11y_controls") == Some(cmd.list_id(p))
  assert attr(input, "a11y_active_descendant") == Some(cmd.item_id(p, "a"))
  assert fire(input, "key_down", "Tab") == None
  let assert Some(#(down, True)) = fire(input, "key_down", "ArrowDown")
  let #(next, _, fx) = cmd.update(state, down, c)
  assert cmd.highlighted(next) == Some("b")
  assert fx == effect.scroll_into_view(cmd.item_id(p, "b"))
  assert cmd.update(next, down, c).0 == state
  assert cmd.update(next, down, cmd.Config(..c, loop: False)).0 == next
  assert cmd.update(state, cmd.Navigate(nav.Previous), c).0 == next
  let assert Some(#(submit, True)) = fire(input, "key_down", "Enter")
  assert cmd.update(next, submit, c).1 == cmd.Invoked("b")
  let filtered = cmd.Config(..c, items: collection.from_items([x, a]))
  assert cmd.parts_highlighted(cmd.connect(next, filtered, identity))
    == Some("a")
  assert cmd.update(next, submit, filtered).1 == cmd.Invoked("a")
  assert cmd.update(next, cmd.Invoke("x"), c).1 == cmd.NoIntent
  let assert Some(#(escape, True)) = fire(input, "key_down", "Escape")
  assert cmd.update(state, escape, c).1 == cmd.Closed(d.Escape)
  let results = cmd.list(p)(glui.column([]))
  assert attr(results, "role") == Some("listbox")
  assert attr(results, "a11y_labelled_by") == Some(cmd.input_id(p))
  let group = cmd.group("tools", "title")(glui.column([]))
  assert attr(group, "role") == Some("group")
  assert attr(group, "a11y_labelled_by") == Some("title")
  let assert [first, disabled, _] = cmd.rows(p)
  let row = first.decorator(glui.text(""))
  assert attr(row, "role") == Some("option")
  assert first.highlighted && attr(row, "selected") == Some("true")
  assert attr(row, "a11y_set_size") == Some("3")
  assert fire(disabled.decorator(glui.text("")), "click", "") == None
  let assert Some(#(invoke, True)) = fire(row, "click", "")
  assert cmd.update(next, invoke, c).1 == cmd.Invoked("a")
  let empty = cmd.Config(..c, items: collection.from_items([]))
  let p = cmd.connect(next, empty, identity)
  assert cmd.is_empty(p) && cmd.parts_highlighted(p) == None
  assert cmd.update(next, submit, empty).1 == cmd.NoIntent
  assert cmd.update(next, invoke, empty).1 == cmd.NoIntent
  let status = cmd.empty(p)(glui.text("No matches"))
  assert attr(status, "role") == Some("status")
  assert attr(status, "a11y_live") == Some("polite")
}
