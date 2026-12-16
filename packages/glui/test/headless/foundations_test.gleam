import gleam/list
import gleam/option.{None, Some}
import glui
import glui/effect
import glui/headless/collection.{Item}
import glui/headless/disclosure as d
import glui/headless/navigation as nav
import glui/headless/part
import glui/headless/presence as p
import glui/headless/typeahead as ta

pub fn run() {
  parts()
  collections()
  navigation()
  keys()
  typeahead()
  disclosure()
  presence()
}

fn parts() {
  let node = glui.text("Choice")
  let identify = fn(child) { glui.id(child, part.item_id("list", "x")) }
  let link = fn(child) { glui.controls(child, [part.id("list", "panel")]) }
  let decorate =
    part.compose([
      part.when(True, identify),
      part.identity(),
      part.when(False, identify),
      link,
    ])
  assert decorate(node)
    == glui.controls(glui.id(node, "list-item-x"), ["list-panel"])
}

fn choices() {
  collection.from_items([
    Item("x", "Ash", True),
    Item("a", "  ALpha  ", False),
    Item("b", "Almond", True),
    Item("c", "Apricot", False),
    Item("d", "Berry", False),
    Item("y", "Apple", True),
  ])
}

fn collections() {
  let a = Item("a", "First", False)
  let duplicate = Item("a", "Second", True)
  let b = Item("b", "Other", True)
  assert collection.new([a, b, duplicate]) == Error(collection.DuplicateId("a"))
  list.each(["", " \t\n"], fn(blank) {
    let invalid = Item(blank, "Blank", False)
    assert collection.new([a, invalid]) == Error(collection.EmptyId)
    let kept = collection.from_items([invalid, a, duplicate, b])
    assert collection.items(kept) == [a, b]
    assert collection.position(kept, "b") == Some(2)
    assert collection.new([a, b]) == Ok(kept)
  })
  let items = choices()
  assert collection.size(items) == 6
  assert collection.get(items, "b") == Some(Item("b", "Almond", True))
  assert collection.get(items, "removed") == None
  assert collection.enabled_ids(items) == ["a", "c", "d"]
  assert collection.is_enabled(items, "c")
  assert !collection.is_enabled(items, "b")
  assert !collection.is_enabled(items, "removed")
  assert collection.position(items, "c") == Some(4)
  assert collection.position(items, "removed") == None
  assert collection.reconcile(items, Some("c")) == Some("c")
  list.each([None, Some("removed"), Some("b")], fn(current) {
    assert collection.reconcile(items, current) == Some("a")
  })
  list.each([collection.from_items([]), collection.from_items([b])], fn(empty) {
    assert collection.enabled(empty) == []
    assert collection.reconcile(empty, Some("b")) == None
    list.each(
      [
        nav.First,
        nav.Last,
        nav.Next,
        nav.Previous,
        nav.PageNext(2),
        nav.PagePrevious(2),
      ],
      fn(step) {
        assert nav.move(empty, None, step, True) == None
      },
    )
  })
}

fn navigation() {
  let items = choices()
  let first = Some("a")
  let middle = Some("c")
  let last = Some("d")
  assert nav.move(items, middle, nav.First, False) == first
  assert nav.move(items, middle, nav.Last, False) == last
  assert nav.move(items, first, nav.Next, False) == middle
  assert nav.move(items, middle, nav.Previous, True) == first
  assert nav.move(items, first, nav.Previous, False) == first
  assert nav.move(items, first, nav.Previous, True) == last
  assert nav.move(items, last, nav.Next, False) == last
  assert nav.move(items, last, nav.Next, True) == first
  assert nav.move(items, first, nav.PageNext(2), False) == last
  assert nav.move(items, last, nav.PagePrevious(2), False) == first
  assert nav.move(items, middle, nav.PageNext(5), False) == last
  assert nav.move(items, middle, nav.PagePrevious(5), False) == first
  assert nav.move(items, middle, nav.PageNext(5), True) == first
  assert nav.move(items, middle, nav.PagePrevious(5), True) == last
  list.each([None, Some("removed"), Some("b")], fn(current) {
    list.each([nav.Next, nav.First, nav.PageNext(2)], fn(step) {
      assert nav.move(items, current, step, True) == first
    })
    list.each([nav.Previous, nav.Last, nav.PagePrevious(2)], fn(step) {
      assert nav.move(items, current, step, False) == last
    })
  })
}

fn keys() {
  assert nav.key_to_move("ArrowLeft", glui.Horizontal, False)
    == Some(nav.Previous)
  assert nav.key_to_move("ArrowRight", glui.Horizontal, False) == Some(nav.Next)
  assert nav.key_to_move("ArrowLeft", glui.Horizontal, True) == Some(nav.Next)
  assert nav.key_to_move("ArrowRight", glui.Horizontal, True)
    == Some(nav.Previous)
  list.each([True, False], fn(rtl) {
    assert nav.key_to_move("ArrowDown", glui.Vertical, rtl) == Some(nav.Next)
    assert nav.key_to_move("ArrowUp", glui.Vertical, rtl) == Some(nav.Previous)
    assert nav.key_to_move("ArrowDown", glui.Horizontal, rtl) == None
    assert nav.key_to_move("ArrowLeft", glui.Vertical, rtl) == None
  })
  assert nav.key_to_move("Home", glui.Horizontal, True) == Some(nav.First)
  assert nav.key_to_move("End", glui.Vertical, False) == Some(nav.Last)
  assert nav.key_to_move("PageDown", glui.Vertical, False)
    == Some(nav.PageNext(10))
  assert nav.key_to_move("PageUp", glui.Horizontal, True)
    == Some(nav.PagePrevious(10))
  assert nav.key_to_move("Enter", glui.Vertical, True) == None
}

fn typeahead() {
  let items = choices()
  let assert #(a, Some("a"), old) = ta.type_char(ta.init(), items, None, " A ")
  let assert #(ap, Some("c"), fresh) = ta.type_char(a, items, Some("a"), "P")
  assert ta.query(ap) == "ap"
  assert ta.expire(ap, old) == ap
  let expired = ta.expire(ap, fresh)
  assert ta.query(expired) == ""
  let assert #(b, Some("d"), _) = ta.type_char(expired, items, Some("c"), "b")
  assert ta.expire(b, old) == b
  let assert #(cycle, Some("c"), _) = ta.type_char(a, items, Some("a"), "a")
  assert ta.query(cycle) == "a"
  let assert #(_, Some("a"), _) = ta.type_char(cycle, items, Some("c"), "A")
  let assert #(al, Some("a"), _) = ta.type_char(a, items, Some("a"), "l")
  let assert #(alm, None, _) = ta.type_char(al, items, Some("a"), "m")
  assert ta.query(alm) == "alm"
  assert ta.query(ta.reset(alm)) == ""
  assert ta.timeout_effect(ta.config(), fresh, Some)
    == effect.after(500, Some(fresh))
}

fn disclosure() {
  let closed = d.init(False)
  assert !d.is_open(closed)
  assert d.last_reason(closed) == None
  let assert #(open, d.Opened) = d.update(closed, d.Open)
  assert d.is_open(open)
  assert d.update(open, d.Open) == #(open, d.Unchanged)
  list.each(
    [d.Escape, d.OutsidePointer, d.OutsideFocus, d.Programmatic],
    fn(reason) {
      let #(dismissed, transition) = d.update(open, d.Close(reason))
      assert transition == d.Closed(reason)
      assert !d.is_open(dismissed)
      assert d.last_reason(dismissed) == Some(reason)
      assert d.update(dismissed, d.Close(d.Trigger))
        == #(dismissed, d.Unchanged)
      assert d.update(dismissed, d.Toggle) == #(open, d.Opened)
    },
  )
  let assert #(toggled, d.Closed(d.Trigger)) = d.update(open, d.Toggle)
  assert d.last_reason(toggled) == Some(d.Trigger)
}

fn presence() {
  let absent = p.init(False)
  assert p.phase(absent) == p.Absent
  assert !p.mounted(absent) && !p.inert(absent)
  assert p.generation(p.init(True)) == 0
  assert p.sync(absent, False, p.AfterMotion) == absent
  let open = p.sync(absent, True, p.AfterMotion)
  assert p.generation(open) == 1
  assert p.sync(open, True, p.Immediate) == open
  let exiting = p.sync(open, False, p.AfterMotion)
  assert p.mounted(exiting) && p.inert(exiting)
  assert p.generation(exiting) == 2
  assert p.sync(exiting, False, p.Immediate) == exiting
  let reopened = p.sync(exiting, True, p.AfterMotion)
  assert p.generation(reopened) == 3
  assert p.finish_exit(reopened, 2) == reopened
  let second = p.sync(reopened, False, p.AfterMotion)
  assert p.generation(second) == 4
  assert p.finish_exit(second, 2) == second
  let closed = p.finish_exit(second, 4)
  assert !p.mounted(closed) && p.generation(closed) == 4
  let immediate = p.sync(open, False, p.Immediate)
  assert !p.mounted(immediate) && p.generation(immediate) == 2
}
