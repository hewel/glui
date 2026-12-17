import gleam/list
import gleam/option.{Some}
import gleam/string
import glui.{type Node, Attribute, Column, Decorated, Handle, Row, Styled, Text}
import glui/headless/accordion as disclosure
import glui/headless/collection.{Item}
import glui/headless/slider as range
import glui/headless/toggle_group.{Multiple, Single}
import glui/motion as m
import glui/style as s
import glui_shadcn/accordion
import glui_shadcn/radio_group as radio
import glui_shadcn/slider
import glui_shadcn/tabs
import glui_shadcn/toggle
import glui_shadcn/toggle_group as group
import glui_shadcn/tokens as t

pub fn run() {
  radios()
  sliders()
  toggles()
  tab_panels()
  accordions()
}

fn identity(value: a) -> a {
  value
}

fn attr(node: Node(msg), key: String) -> String {
  case node {
    Handle(child, _, _, _) | Styled(child, _) -> attr(child, key)
    Decorated(_, Attribute(name, value)) if name == key -> value
    Decorated(child, _) -> attr(child, key)
    _ -> panic as { "Missing attribute: " <> key }
  }
}

fn children(node: Node(msg)) -> List(Node(msg)) {
  case node {
    Decorated(child, _) | Handle(child, _, _, _) | Styled(child, _) ->
      children(child)
    Column(nodes) | Row(nodes) -> nodes
    _ -> panic as "Expected a container"
  }
}

fn no_handlers(node: Node(msg)) {
  case node {
    Decorated(child, _) | Styled(child, _) -> no_handlers(child)
    Handle(_, event, _, _) -> panic as { "Unexpected handler: " <> event }
    _ -> Nil
  }
}

fn has_style(node: Node(msg), style: s.Style) -> Bool {
  case node {
    Decorated(child, _) | Handle(child, _, _, _) -> has_style(child, style)
    Styled(child, styles) ->
      list.contains(styles, style) || has_style(child, style)
    _ -> False
  }
}

type Attendance {
  InPerson
  Remote
  Hybrid
}

fn radios() {
  let items = [
    radio.item("room", InPerson, "In person"),
    radio.Item("both", Hybrid, "Hybrid", Some("Unavailable"), True),
    radio.item("call", Remote, "Remote"),
  ]
  let root =
    radio.radio_group(
      "location",
      "Location",
      items,
      Some("call"),
      False,
      identity,
    )
  assert attr(root, "role") == "radiogroup"
  assert attr(root, "roving") == "true"
  let assert [room, both, call] = children(root)
  assert attr(room, "role") == "radio"
  assert attr(room, "checked") == "false"
  assert attr(room, "tab_index") == "-1"
  assert attr(call, "checked") == "true"
  assert attr(call, "tab_index") == "0"
  assert attr(both, "disabled") == "true"
  assert attr(both, "tab_index") == "-1"
  no_handlers(both)
  let assert Handle(_, _, _, move) = room
  assert move("ArrowDown") == #("call", True)
  let assert [Styled(Column([Styled(_, dot)]), ring), ..] = children(call)
  assert list.contains(ring, s.w_px(16))
  assert list.contains(dot, s.w_px(8))
  let disabled =
    radio.radio_group(
      "location",
      "Location",
      items,
      Some("call"),
      True,
      identity,
    )
  list.each(children(disabled), no_handlers)
}

fn sliders() {
  let bounds = range.range(10, 110, 5)
  list.each([#(10, 0), #(60, 50), #(110, 100)], fn(sample) {
    let #(value, offset) = sample
    let node =
      slider.slider("volume", "Volume", bounds, value, 116, False, identity)
    assert attr(node, "role") == "slider"
    assert attr(node, "a11y_min") == "10"
    assert attr(node, "a11y_max") == "110"
    let assert [Styled(Column([Styled(_, fill)]), track), Styled(_, thumb)] =
      children(node)
    assert list.contains(track, s.w_px(100))
    assert list.contains(fill, s.w_px(offset))
    assert list.contains(thumb, s.left(offset))
    let assert Handle(_, event, False, key) = node
    assert string.starts_with(event, "key_down:")
    assert string.contains(event, "ArrowRight")
    assert key("End") == #(110, True)
  })
  let vertical =
    slider.slider_with(
      "volume",
      "Volume",
      bounds,
      62,
      range.Geometry(120, 10, glui.Vertical, False),
      False,
      identity,
      slider.styles(),
    )
  assert attr(vertical, "a11y_value") == "60"
  let assert [Styled(Column([Styled(_, fill)]), _), Styled(_, thumb)] =
    children(vertical)
  assert list.contains(fill, s.h_px(50))
  assert list.contains(thumb, s.bottom(52))
  let rtl =
    slider.slider_with(
      "volume",
      "Volume",
      bounds,
      35,
      range.Geometry(116, 8, glui.Horizontal, True),
      True,
      identity,
      slider.styles(),
    )
  let assert [_, Styled(_, thumb)] = children(rtl)
  assert list.contains(thumb, s.right(25))
  no_handlers(rtl)
}

const entries = [Item("a", "Account", False), Item("b", "Billing", False)]

fn toggles() {
  let single =
    group.toggle_group(
      "view",
      "View",
      entries,
      Single(Some("a")),
      False,
      toggle.Default,
      t.Md,
      False,
      identity,
    )
  let assert [first, second] = children(single)
  assert attr(first, "pressed") == "true"
  assert attr(second, "pressed") == "false"
  let multiple =
    group.toggle_group(
      "view",
      "View",
      entries,
      Multiple(["a", "b"]),
      True,
      toggle.Outline,
      t.Sm,
      False,
      identity,
    )
  let assert [first, second] = children(multiple)
  assert attr(first, "pressed") == "true"
  assert attr(second, "pressed") == "true"
  let assert Handle(_, "click", _, click) = first
  assert click("") == #(Multiple(["b"]), True)
}

fn tab_panels() {
  let root =
    tabs.tabs("settings", entries, Some("b"), identity, Text("Invoices"))
  let assert [strip, body] = children(root)
  assert attr(strip, "role") == "tablist"
  let assert [first, second] = children(strip)
  assert attr(first, "role") == "tab"
  assert attr(first, "selected") == "false"
  assert attr(second, "selected") == "true"
  assert attr(body, "role") == "tabpanel"
  assert attr(second, "a11y_controls") == attr(body, "id")
  assert attr(body, "a11y_labelled_by") == attr(second, "id")
  let assert [Text("Invoices")] = children(body)
  let parts =
    tabs.connect(
      "settings",
      entries,
      Some("b"),
      glui.Vertical,
      False,
      True,
      identity,
    )
  let assert Column([]) = tabs.panel(parts, "a", [Text("Profile")])
}

fn accordions() {
  let sections = list.map(entries, fn(entry) { #(entry, [Text(entry.label)]) })
  let single =
    accordion.accordion(
      "faq",
      sections,
      ["a"],
      disclosure.Single(False),
      identity,
    )
  let assert [first, second] = children(single)
  let assert [open, body] = children(first)
  let assert [closed, hidden_body] = children(second)
  assert attr(open, "a11y_expanded") == "true"
  assert attr(closed, "a11y_expanded") == "false"
  assert attr(open, "a11y_controls") == attr(body, "id")
  assert attr(body, "a11y_labelled_by") == attr(open, "id")
  assert attr(body, "inert") == "false"
  assert has_style(body, s.collapse(open: True, over: t.enter))
  assert attr(hidden_body, "a11y_hidden") == "true"
  assert attr(hidden_body, "inert") == "true"
  assert has_style(hidden_body, s.collapse(open: False, over: t.enter))
  let assert [_, open_chevron] = children(open)
  let assert [_, closed_chevron] = children(closed)
  assert attr(open_chevron, "image") == "icon:chevron_down"
  assert has_style(open_chevron, s.rotate(180))
  assert has_style(open_chevron, s.transition(m.Rotate, over: t.toggle))
  assert attr(closed_chevron, "image") == "icon:chevron_down"
  assert has_style(closed_chevron, s.rotate(0))
  let assert Handle(_, "click", _, click) = closed
  assert click("") == #(["b"], True)
  let multiple =
    accordion.accordion(
      "faq",
      sections,
      ["a", "b"],
      disclosure.Multiple,
      identity,
    )
  list.each(children(multiple), fn(section) {
    let assert [trigger, region] = children(section)
    assert attr(trigger, "a11y_expanded") == "true"
    assert attr(region, "role") == "region"
    assert attr(region, "a11y_labelled_by") == attr(trigger, "id")
  })
}
