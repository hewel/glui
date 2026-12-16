import gleam/function.{identity}
import gleam/list
import gleam/option.{None, Some}
import glui
import glui/effect
import glui/headless/collection.{Item}
import glui/headless/disclosure as d
import glui/headless/navigation as nav
import glui/headless/presence
import glui/headless/select as s

pub fn run() {
  opening()
  reconcile()
  keyboard()
  search()
  parts()
  exits()
}

fn config(selected) {
  s.config(
    "fruit",
    collection.from_items([
      Item("a", "Apple", False),
      Item("x", "Avocado", True),
      Item("b", "Apricot", False),
      Item("c", "Almond", False),
    ]),
    selected,
  )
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
  let trigger = s.trigger(s.connect(state, c, identity))(glui.button("fruit"))
  let assert Some(#(event, stop)) = fire(trigger, "key_down", key)
  let #(next, intent, _) = s.update(state, event, c)
  #(next, intent, stop)
}

fn opening() {
  list.each([None, Some("x"), Some("gone")], fn(selected) {
    let assert #(state, s.Opened, fx) =
      s.update(s.init(), s.Open, config(selected))
    assert s.highlighted(state) == Some("a")
    assert fx == effect.scroll_into_view("fruit-item-a")
  })
  let c = config(Some("b"))
  let assert #(state, s.Opened, _) = s.update(s.init(), s.Toggle, c)
  assert s.highlighted(state) == Some("b")
  assert key(s.init(), c, "Space") == #(state, s.Opened, True)
  let assert #(closed, s.Closed(d.Trigger), _) = s.update(state, s.Toggle, c)
  assert !s.is_open(closed)
  let disabled = s.Config(..c, disabled: True)
  let empty =
    s.Config(..c, items: collection.from_items([Item("x", "Avocado", True)]))
  list.each([disabled, empty], fn(c) {
    list.each([s.Open, s.Toggle, s.Navigate(nav.Next)], fn(event) {
      assert s.update(s.init(), event, c)
        == #(s.init(), s.NoIntent, effect.none())
    })
  })
}

fn reconcile() {
  let c = config(Some("b"))
  let #(state, _, _) = s.update(s.init(), s.Open, c)
  list.each(["x", "missing"], fn(id) {
    assert s.update(state, s.Choose(id), c)
      == #(state, s.NoIntent, effect.none())
    assert s.update(state, s.Highlight(id), c)
      == #(state, s.NoIntent, effect.none())
  })
  let a = Item("a", "Apple", False)
  let b = Item("b", "Apricot", False)
  let last = Item("c", "Almond", False)
  let reordered = s.Config(..c, items: collection.from_items([last, b, a]))
  assert s.highlighted(s.connect(state, reordered, identity)) == Some("b")
  assert s.highlighted(key(state, reordered, "ArrowDown").0) == Some("a")
  list.each([[last, a], [Item(..b, disabled: True), last, a]], fn(items) {
    let filtered = s.Config(..c, items: collection.from_items(items))
    assert s.highlighted(s.connect(state, filtered, identity)) == Some("c")
    let assert #(next, s.NoIntent, _) = s.update(state, s.Choose("b"), filtered)
    assert s.highlighted(next) == Some("c")
    assert key(state, filtered, "Enter").1 == s.Selected("c")
    assert s.highlighted(key(state, filtered, "ArrowDown").0) == Some("a")
  })
}

fn keyboard() {
  let c = config(None)
  let assert #(first, s.Opened, True) = key(s.init(), c, "ArrowDown")
  assert s.highlighted(first) == Some("a")
  let assert #(next, s.NoIntent, True) = key(first, c, "ArrowDown")
  assert s.highlighted(next) == Some("b")
  assert key(next, c, "ArrowUp").0 == first
  assert key(first, c, "ArrowUp").0 == first
  let last = key(next, c, "End").0
  assert s.highlighted(last) == Some("c")
  assert key(last, c, "Home").0 == first
  assert key(first, c, "PageDown").0 == last
  assert key(last, c, "PageUp").0 == first
  list.each(["Enter", "Space"], fn(k) {
    let assert #(closed, s.Selected("b"), True) = key(next, c, k)
    assert !s.is_open(closed) && !s.mounted(closed)
    assert s.selected(s.connect(closed, c, identity)) == None
  })
  list.each(["Tab", "Shift+Tab"], fn(k) {
    let assert #(closed, s.Closed(d.OutsideFocus), False) = key(next, c, k)
    assert !s.is_open(closed)
  })
  let content = s.content(s.connect(next, c, identity))(glui.column([]))
  let assert Some(#(event, True)) = fire(content, "layer_escape", "")
  let assert #(closed, s.Closed(d.Escape), _) = s.update(next, event, c)
  assert s.highlighted(closed) == None
  assert !s.is_open(closed)
}

fn search() {
  let c = config(None)
  let assert #(first, s.Opened, True) = key(s.init(), c, "a")
  assert s.highlighted(first) == Some("a")
  let assert #(second, s.NoIntent, fx) = s.update(first, s.Type("a"), c)
  assert s.highlighted(second) == Some("b")
  assert fx
    == effect.batch([
      effect.scroll_into_view("fruit-item-b"),
      effect.after(500, s.ClearSearch(2)),
    ])
  let #(stale, _, _) = s.update(second, s.ClearSearch(1), c)
  let assert #(matched, s.NoIntent, True) = key(stale, c, "l")
  assert s.highlighted(matched) == Some("c")
  let #(expired, _, _) = s.update(second, s.ClearSearch(2), c)
  assert s.highlighted(key(expired, c, "l").0) == Some("b")
  let closed = key(matched, c, "Escape").0
  assert key(closed, c, "a").1 == s.Opened
}

fn parts() {
  let c = config(Some("b"))
  let closed = s.trigger(s.connect(s.init(), c, identity))(glui.text("fruit"))
  assert attr(closed, "a11y_expanded") == Some("false")
  assert attr(closed, "a11y_active_descendant") == None
  assert fire(closed, "click", "") == Some(#(s.Toggle, True))
  assert fire(closed, "expand", "") == Some(#(s.Open, True))
  let state = key(s.init(), c, "End").0
  let p = s.connect(state, c, identity)
  assert s.is_open(p) && s.mounted(p) && !s.inert(p)
  let trigger = s.trigger(p)(glui.text("fruit"))
  let content = s.content(p)(glui.column([]))
  assert attr(trigger, "role") == Some("combobox")
  assert attr(trigger, "a11y_has_popup") == Some("listbox")
  assert attr(trigger, "a11y_expanded") == Some("true")
  assert attr(trigger, "a11y_controls") == Some(s.content_id(p))
  assert attr(trigger, "a11y_active_descendant") == Some(s.item_id(p, "c"))
  assert fire(trigger, "collapse", "") == Some(#(s.Close(d.Programmatic), True))
  assert attr(content, "role") == Some("listbox")
  assert attr(content, "a11y_labelled_by") == Some(s.trigger_id(p))
  assert attr(content, "anchor")
    == Some("bottom,start,8,8,true,true,id:" <> s.trigger_id(p))
  assert attr(content, "anchor_width") == Some("at_least")
  assert attr(content, "anchor_max_available_height") == Some("true")
  assert attr(content, "layer") == Some("non_modal")
  assert attr(content, "layer_trigger") == Some(s.trigger_id(p))
  let assert [a, x, b, last] = s.rows(p)
  assert !a.selected && !a.highlighted && !x.selected && !x.highlighted
  assert b.selected && !b.highlighted && s.selected_item(p) == Some(b.item)
  assert !last.selected && last.highlighted
  let row = last.decorator(glui.text(last.item.label))
  assert attr(row, "id") == attr(trigger, "a11y_active_descendant")
  assert attr(row, "role") == Some("option")
  assert attr(row, "a11y_pos_in_set") == Some("4")
  assert attr(row, "a11y_set_size") == Some("4")
  assert attr(b.decorator(glui.text("")), "selected") == Some("true")
  assert fire(row, "click", "") == Some(#(s.Choose("c"), True))
  assert fire(row, "pointer_enter", "") == Some(#(s.Highlight("c"), False))
  assert fire(x.decorator(glui.text("")), "click", "") == None
}

fn exits() {
  let c = s.Config(..config(None), exit: presence.AfterMotion)
  let #(state, _, _) = s.update(s.init(), s.Open, c)
  let assert #(leaving, s.Selected("a"), fx) = s.update(state, s.Choose("a"), c)
  assert fx == effect.none()
  assert !s.is_open(leaving) && s.mounted(leaving) && s.inert(leaving)
  assert attr(
      s.content(s.connect(leaving, c, identity))(glui.column([])),
      "inert",
    )
    == Some("true")
  assert !s.mounted(s.update(leaving, s.ExitFinished(2), c).0)
  let #(again, _, _) = s.update(leaving, s.Open, c)
  assert s.is_open(s.update(again, s.ExitFinished(2), c).0)
  let second = s.update(again, s.Close(d.Escape), c).0
  assert s.inert(s.update(second, s.ExitFinished(2), c).0)
  assert !s.mounted(s.update(second, s.ExitFinished(4), c).0)
  let immediate = s.Config(..c, exit: presence.Immediate)
  assert !s.mounted(s.update(state, s.Close(d.Programmatic), immediate).0)
}
