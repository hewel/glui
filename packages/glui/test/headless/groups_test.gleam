import gleam/function.{identity}
import gleam/list
import gleam/option.{None, Some}
import glui
import glui/headless/accordion
import glui/headless/collection.{Item}
import glui/headless/radio_group
import glui/headless/slider
import glui/headless/tabs
import glui/headless/toggle_group.{Multiple, Single, toggle_selection}

const a = Item("a", "Alpha", False)

const b = Item("b", "Beta", True)

const c = Item("c", "Charlie", False)

const d = Item("d", "Delta", False)

const horizontal = "key_down:ArrowLeft|ArrowRight|Home|End"

const vertical = "key_down:ArrowUp|ArrowDown|Home|End"

const slider_keys =
  "key_down:ArrowLeft|ArrowRight|ArrowUp|ArrowDown|PageUp|PageDown|Home|End"

pub fn run() {
  let items = collection.from_items([a, b, c, d])
  radios(items)
  tab_panels(items)
  toggles(items)
  sliders()
  accordions(items)
}

fn attr(node: glui.Node(msg), key: String) {
  case node {
    glui.Decorated(_, glui.Attribute(name, value)) if name == key -> Some(value)
    glui.Decorated(child, _) | glui.Handle(child, _, _, _) -> attr(child, key)
    _ -> None
  }
}

fn handler(node: glui.Node(msg), event: String) {
  case node {
    glui.Handle(_, name, False, handle) if name == event -> handle
    glui.Decorated(child, _) | glui.Handle(child, _, _, _) ->
      handler(child, event)
    _ -> panic as { "Missing handler: " <> event }
  }
}

fn disabled(node: glui.Node(msg)) {
  assert attr(node, "disabled") == Some("true")
  assert attr(node, "tab_index") == Some("-1")
  no_handlers(node)
}

fn no_handlers(node: glui.Node(msg)) {
  case node {
    glui.Decorated(child, _) -> no_handlers(child)
    glui.Text(_) -> Nil
    _ -> panic as "Unexpected handler"
  }
}

fn radios(items: collection.Collection) {
  let config = radio_group.config("size", items, Some("c"), identity)
  let parts = radio_group.connect(config)
  let root = radio_group.root(parts)(glui.row([]))
  assert attr(root, "roving") == Some("true")
  assert attr(root, "role") == Some("radiogroup")
  let radio = fn(item) { radio_group.item(parts, item)(glui.text(item.label)) }
  assert list.map(collection.items(items), fn(item) {
      attr(radio(item), "tab_index")
    })
    == [Some("-1"), Some("-1"), Some("0"), Some("-1")]
  disabled(radio(b))
  assert attr(radio(c), "checked") == Some("true")
  assert attr(radio(c), "a11y_pos_in_set") == Some("3")
  assert attr(radio(c), "a11y_set_size") == Some("4")
  assert handler(radio(a), "click")("") == #("a", True)
  let keys = handler(radio(a), horizontal)
  assert keys("ArrowRight") == #("c", True)
  assert keys("ArrowLeft") == #("d", True)
  assert keys("End") == #("d", True)
  assert handler(radio(d), horizontal)("Home") == #("a", True)
  let rtl = radio_group.connect(radio_group.Config(..config, rtl: True))
  assert handler(radio_group.item(rtl, a)(glui.text("")), horizontal)(
      "ArrowLeft",
    )
    == #("c", True)
  let column =
    radio_group.connect(
      radio_group.Config(..config, orientation: glui.Vertical, rtl: True),
    )
  let keys = handler(radio_group.item(column, c)(glui.text("")), vertical)
  assert keys("ArrowUp") == #("a", True)
  assert keys("ArrowDown") == #("d", True)
  list.each([None, Some("b"), Some("missing")], fn(selected) {
    let fallback =
      radio_group.connect(
        radio_group.Config(
          ..config,
          selected: selected,
          items: collection.from_items([b, c, d]),
        ),
      )
    assert radio_group.is_tab_stop(fallback, "c")
    assert !radio_group.is_selected(fallback, "c")
    assert attr(radio_group.item(fallback, c)(glui.text("")), "tab_index")
      == Some("0")
  })
  let locked = radio_group.connect(radio_group.Config(..config, disabled: True))
  disabled(radio_group.item(locked, c)(glui.text("")))
}

fn tab_panels(items: collection.Collection) {
  let config =
    tabs.Config(
      "docs",
      items,
      Some("a"),
      glui.Horizontal,
      False,
      False,
      identity,
    )
  let parts = tabs.connect(config)
  let list = tabs.list(parts)(glui.row([]))
  assert attr(list, "id") == Some("docs-list")
  assert attr(list, "role") == Some("tablist")
  assert attr(list, "roving") == Some("true")
  let tab = tabs.trigger(parts, a)(glui.text(""))
  let panel = tabs.panel(parts, "a")(glui.text(""))
  assert attr(tab, "role") == Some("tab")
  assert attr(tab, "selected") == Some("true")
  assert attr(tab, "tab_index") == Some("0")
  assert attr(tab, "id") == Some("docs-tab-a")
  assert attr(panel, "id") == Some("docs-panel-a")
  assert attr(panel, "role") == Some("tabpanel")
  assert attr(panel, "tab_index") == Some("0")
  assert attr(tab, "a11y_controls") == attr(panel, "id")
  assert attr(panel, "a11y_labelled_by") == attr(tab, "id")
  assert attr(tabs.panel(parts, "c")(glui.text("")), "tab_index") == Some("-1")
  disabled(tabs.trigger(parts, b)(glui.text("")))
  assert handler(tab, horizontal)("ArrowLeft") == #("a", True)
  let loop = tabs.connect(tabs.Config(..config, loop: True, rtl: True))
  let keys = handler(tabs.trigger(loop, a)(glui.text("")), horizontal)
  assert keys("ArrowRight") == #("d", True)
  assert keys("ArrowLeft") == #("c", True)
}

fn toggles(items: collection.Collection) {
  let one = Single(Some("a"))
  assert toggle_selection(one, "a", False) == one
  assert toggle_selection(one, "a", True) == Single(None)
  assert toggle_selection(one, "c", False) == Single(Some("c"))
  let many = toggle_selection(Multiple(["a"]), "c", False)
  assert many == Multiple(["a", "c"])
  assert toggle_selection(many, "a", False) == Multiple(["c"])
  let config =
    toggle_group.Config(
      "format",
      items,
      one,
      True,
      glui.Horizontal,
      False,
      False,
      identity,
    )
  let parts = toggle_group.connect(config)
  assert attr(toggle_group.root(parts)(glui.row([])), "roving") == Some("true")
  let button = toggle_group.item(parts, a)(glui.text(""))
  assert attr(button, "pressed") == Some("true")
  assert attr(toggle_group.item(parts, c)(glui.text("")), "pressed")
    == Some("false")
  assert handler(button, "click")("") == #(Single(None), True)
  assert handler(button, horizontal)("ArrowRight") == #(Single(Some("c")), True)
  let multi =
    toggle_group.connect_with_focus(
      toggle_group.Config(..config, selection: many),
      Some("c"),
      fn(id) { Single(Some(id)) },
    )
  let button = toggle_group.item(multi, c)(glui.text(""))
  assert attr(button, "tab_index") == Some("0")
  assert attr(toggle_group.item(multi, a)(glui.text("")), "tab_index")
    == Some("-1")
  assert handler(button, horizontal)("ArrowRight") == #(Single(Some("d")), True)
  assert handler(button, "click")("") == #(Multiple(["a"]), True)
}

fn sliders() {
  assert slider.range(10, -5, 0) == slider.Range(-5, 10, 1)
  let range = slider.range(10, 110, 5)
  assert slider.clamp(range, -5) == 10
  assert slider.clamp(range, 12) == 10
  assert slider.clamp(range, 13) == 15
  assert slider.clamp(range, 111) == 110
  assert slider.percent(range, 60) == 0.5
  assert slider.percent(slider.range(4, 4, 2), 4) == 0.0
  assert slider.step_by(slider.range(0, 10, 3), 10, -1) == 9
  let track = slider.Geometry(120, 10, glui.Horizontal, False)
  let rtl = slider.Geometry(..track, rtl: True)
  let column = slider.Geometry(..rtl, orientation: glui.Vertical)
  assert slider.from_pointer(range, track, "35,0") == Some(35)
  assert slider.from_pointer(range, rtl, "35,0") == Some(85)
  assert slider.from_pointer(range, column, "35,85") == Some(35)
  assert slider.from_pointer(range, track, "-1,0") == Some(10)
  assert slider.from_pointer(range, track, "130,0") == Some(110)
  assert slider.from_pointer(range, slider.horizontal(0), "1,2") == None
  assert slider.from_pointer(range, track, "bad,0") == None
  let node =
    slider.root("speed", range, 61, rtl, False, identity)(glui.text(""))
  assert attr(node, "a11y_min") == Some("10")
  assert attr(node, "a11y_max") == Some("110")
  assert attr(node, "a11y_value") == Some("60")
  assert attr(node, "tab_index") == Some("0")
  let keys = handler(node, slider_keys)
  assert keys("ArrowLeft") == #(65, True)
  assert keys("ArrowRight") == #(55, True)
  assert keys("ArrowUp") == #(65, True)
  assert keys("ArrowDown") == #(55, True)
  assert keys("PageUp") == #(110, True)
  assert keys("PageDown") == #(10, True)
  assert keys("Home") == #(10, True)
  assert keys("End") == #(110, True)
  assert handler(node, "increment")("") == #(65, True)
  assert handler(node, "decrement")("") == #(55, True)
  assert handler(node, "pointer_down")("35.5,0") == #(85, False)
  assert handler(node, "drag_start")("40,0,5,0,35,0") == #(80, False)
  assert handler(node, "drag")("90,0,55,0,35,0") == #(30, True)
  disabled(
    slider.root("speed", range, 60, track, True, identity)(glui.text("")),
  )
}

fn accordions(items: collection.Collection) {
  let fixed = accordion.Single(False)
  let initial = accordion.init(["a"])
  assert accordion.is_expanded(initial, "a")
  assert accordion.update(initial, accordion.Close("a"), fixed)
    == #(initial, ["a"])
  assert accordion.toggle_ids(["a"], "a", fixed) == ["a"]
  assert accordion.toggle_ids(["a"], "c", fixed) == ["c"]
  assert accordion.toggle_ids(["a"], "a", accordion.Single(True)) == []
  let #(both, ids) =
    accordion.update(initial, accordion.Open("c"), accordion.Multiple)
  assert ids == ["a", "c"]
  assert accordion.expanded(both) == ids
  assert accordion.update(both, accordion.Open("c"), accordion.Multiple)
    == #(both, ids)
  assert accordion.update(both, accordion.Toggle("c"), accordion.Multiple)
    == #(initial, ["a"])
  let parts =
    accordion.connect(
      "faq",
      items,
      ids,
      accordion.Multiple,
      glui.Vertical,
      identity,
    )
  assert accordion.is_expanded(parts, "c")
  let button = accordion.trigger(parts, a)(glui.text(""))
  let content = accordion.content(parts, "a")(glui.text(""))
  assert attr(button, "role") == Some("button")
  assert attr(button, "a11y_expanded") == Some("true")
  assert attr(content, "role") == Some("region")
  assert attr(button, "a11y_controls") == Some("faq-content-a")
  assert attr(content, "a11y_labelled_by") == Some("faq-trigger-a")
  assert attr(button, "a11y_controls") == attr(content, "id")
  assert attr(content, "a11y_labelled_by") == attr(button, "id")
  assert handler(button, "click")("") == #(["c"], True)
  disabled(accordion.trigger(parts, b)(glui.text("")))
}
