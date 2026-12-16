import gleam/function.{identity}
import gleam/list
import gleam/option.{None, Some}
import glui
import glui/anchor
import glui/effect
import glui/headless/collection.{Item}
import glui/headless/disclosure as d
import glui/headless/menu as m
import glui/headless/menubar as b
import glui/headless/navigation as nav
import glui/headless/presence

pub fn run() {
  dropdown()
  submenu()
  context_menu()
  menubar()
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
    glui.Handle(_, name, False, handle) if name == event -> Some(handle(data))
    glui.WithLifecycle(child, _)
    | glui.Decorated(child, _)
    | glui.Handle(child, _, _, _) -> fire(child, event, data)
    _ -> None
  }
}

fn key(state, c, key) {
  let node = m.content(m.connect(state, c, identity))(glui.column([]))
  let assert Some(#(event, stop)) = fire(node, "key_down", key)
  let #(next, intent, fx) = m.update(state, event, c)
  #(next, intent, stop, fx)
}

fn dropdown() {
  let c =
    m.config("file", [
      m.action_item("x", "Print", True),
      m.action_item("new", "New", False),
      m.action_item("y", "Paste", True),
      m.checkbox_item_entry("pin", "Pin", glui.Mixed, False),
      m.radio_item_entry("sort", "Sort", True, False),
    ])
  let placement =
    anchor.placement(anchor.Top) |> anchor.align(anchor.Center) |> anchor.gap(6)
  let c = m.Config(..c, anchor_mode: m.TriggerAnchor(placement))
  let trigger = m.trigger(m.connect(m.init(), c, identity))(glui.button("File"))
  let assert Some(#(m.Open, True)) =
    fire(trigger, "key_down:ArrowDown|Enter|Space| ", "ArrowDown")
  let assert #(state, m.Opened, fx) = m.update(m.init(), m.Toggle, c)
  assert fx == effect.focus("file-item-new")
  assert m.highlighted(state) == Some("new")
  let parts = m.connect(state, c, identity)
  assert attr(m.content(parts)(glui.column([])), "anchor")
    == Some("top,center,6,8,true,true,id:" <> m.trigger_id(parts))
  list.each(["x", "missing"], fn(id) {
    assert m.update(state, m.Activate(id), c)
      == #(state, m.NoIntent, effect.none())
  })
  let last = key(state, c, "ArrowUp").0
  assert m.highlighted(last) == Some("sort")
  assert key(state, c, "End").0 == last
  assert key(last, c, "Home").0 == state
  assert key(last, c, "ArrowDown").0 == state
  let assert #(pin, _, True, fx) = key(state, c, "ArrowDown")
  assert fx == effect.focus("file-item-pin")
  assert m.highlighted(key(state, c, "p").0) == Some("pin")
  let assert #(next, m.Invoked("pin"), True, _) = key(pin, c, "Space")
  assert m.is_open(next)
  let assert [_, _, _, check, radio] = m.rows(m.connect(next, c, identity))
  let checkbox = check.decorator(glui.text("Pin"))
  assert attr(checkbox, "role") == Some("menuitemcheckbox")
  assert attr(checkbox, "checked") == Some("mixed")
  let choice = radio.decorator(glui.text("Sort"))
  assert attr(choice, "role") == Some("menuitemradio")
  assert attr(choice, "checked") == Some("true")
  list.each(["Enter", "Space"], fn(k) {
    let assert #(closed, m.Invoked("new"), True, _) = key(state, c, k)
    assert !m.mounted(closed)
  })
  let animated = m.Config(..c, exit: presence.AfterMotion)
  let tab = key(state, animated, "Tab")
  let assert #(exiting, m.Closed(d.OutsideFocus), False, _) = tab
  assert key(state, animated, "Shift+Tab") == tab
  assert m.inert(exiting) && m.mounted(exiting)
  let reopened = m.update(exiting, m.Open, animated).0
  assert m.is_open(m.update(reopened, m.ExitFinished(2), animated).0)
  let second = m.update(reopened, m.Close(d.Escape), animated).0
  assert m.inert(m.update(second, m.ExitFinished(2), animated).0)
  assert !m.mounted(m.update(second, m.ExitFinished(4), animated).0)
  let empty = m.update(m.init(), m.Open, m.config("empty", []))
  assert empty.2 == effect.focus("empty-content")
}

fn submenu() {
  let c =
    m.config("file", [
      m.action_item("new", "New", False),
      m.sub_trigger_entry("more", "More", "recent", False),
    ])
  let parent = m.update(m.init(), m.Open, c).0
  let assert #(opened, m.SubmenuOpened("recent"), _) =
    m.update(parent, m.OpenSubmenu("recent"), c)
  assert m.highlighted(opened) == Some("more")
  assert m.open_submenu(opened) == Some("recent")
  let p = m.connect(opened, c, identity)
  let assert [_, row] = m.rows(p)
  let trigger = row.decorator(glui.text("More"))
  assert fire(trigger, "pointer_enter", "")
    == Some(#(m.OpenSubmenu("recent"), False))
  let child = m.submenu_config("recent", m.content_id(p), [])
  let child_state = m.update(m.init(), m.Open, child).0
  let content =
    m.content(m.connect(child_state, child, identity))(glui.column([]))
  assert attr(content, "layer_parent") == Some("file-content")
  assert attr(content, "layer_trigger") == attr(trigger, "id")
  assert attr(trigger, "a11y_controls") == attr(content, "id")
  assert !m.is_open(key(child_state, child, "ArrowLeft").0)
  let assert #(back, m.SubmenuClosed, True, _) = key(opened, c, "Escape")
  assert m.is_open(back) && m.open_submenu(back) == None
  let assert #(closed, m.Closed(d.Escape), True, _) = key(back, c, "Escape")
  assert !m.is_open(closed)
  assert key(back, c, "ArrowRight").0 == opened
  let rtl = m.Config(..c, rtl: True)
  assert key(back, rtl, "ArrowLeft").0 == opened
  assert key(opened, rtl, "ArrowRight").0 == back
}

fn context_menu() {
  let c = m.context_config("edit", [])
  let trigger =
    m.context_trigger(m.connect(m.init(), c, identity))(glui.text("Edit"))
  let assert Some(#(event, True)) = fire(trigger, "context_menu", "123,45")
  assert event == m.OpenAt(123, 45)
  let state = m.update(m.init(), event, c).0
  assert m.anchor_point(m.connect(state, c, identity)) == Some(#(123, 45))
  assert fire(trigger, "context_menu", "") == Some(#(m.Open, True))
}

fn menubar() {
  let file = Item("file", "File", False)
  let edit = Item("edit", "Edit", False)
  let c =
    b.config(
      "main",
      collection.from_items([Item("x", "Disabled", True), file, edit]),
    )
  let assert #(first, b.MenuFocused("file"), fx) =
    b.update(b.init(), b.ActivateKey, c)
  assert fx == effect.focus("file-trigger")
  assert b.update(first, b.HoverMenu("edit"), c).0 == first
  let assert #(last, b.MenuFocused("edit"), _) =
    b.update(first, b.StepMenu(nav.Previous), c)
  assert !b.is_open(last)
  let keys = "key_down:ArrowLeft|ArrowRight|ArrowDown|Home|End|Escape"
  let active =
    b.trigger(b.connect(last, c, identity), edit)(glui.button("Edit"))
  let assert Some(#(down, True)) = fire(active, keys, "ArrowDown")
  let assert #(opened, b.MenuOpened("edit"), _) = b.update(last, down, c)
  let trigger =
    b.trigger(b.connect(opened, c, identity), edit)(glui.button("Edit"))
  let assert Some(#(right, True)) = fire(trigger, keys, "ArrowRight")
  let assert #(wrapped, b.MenuOpened("file"), _) = b.update(opened, right, c)
  assert b.open_menu(wrapped) == Some("file")
  let assert #(switched, b.MenuOpened("edit"), _) =
    b.update(wrapped, b.HoverMenu("edit"), c)
  assert b.active(switched) == Some("edit")
  let assert Some(#(escape, True)) = fire(trigger, keys, "Escape")
  let assert #(closed, b.Closed(d.Escape), fx) = b.update(switched, escape, c)
  assert !b.is_open(closed)
  assert fx == effect.focus("edit-trigger")
}
