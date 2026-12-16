import gleam/function.{identity}
import gleam/list
import gleam/option.{None, Some}
import glui
import glui/headless/checkbox
import glui/headless/collapsible
import glui/headless/switch
import glui/headless/toggle

pub fn run() {
  checkboxes()
  switches()
  toggles()
  collapsibles()
}

fn attr(node: glui.Node(msg), key: String) {
  case node {
    glui.Decorated(_, glui.Attribute(name, value)) if name == key -> Some(value)
    glui.Decorated(child, _) | glui.Handle(child, _, _, _) -> attr(child, key)
    _ -> None
  }
}

fn handlers(node: glui.Node(msg)) {
  case node {
    glui.Decorated(child, _) -> handlers(child)
    glui.Handle(child, name, capture, handler) -> [
      #(name, capture, handler),
      ..handlers(child)
    ]
    glui.Button(_) | glui.Text(_) -> []
    _ -> panic as "Unexpected control wrapper"
  }
}

fn assert_activation(node: glui.Node(msg), expected: msg) {
  assert attr(node, "disabled") == Some("false")
  let assert [#("click", False, activate)] = handlers(node)
  assert activate("") == #(expected, True)
}

fn assert_disabled(node: glui.Node(msg)) {
  assert attr(node, "disabled") == Some("true")
  let assert [] = handlers(node)
}

fn checkboxes() {
  let button = glui.button("Select all")
  list.each([
    #(glui.Mixed, "mixed", glui.Checked),
    #(glui.Unchecked, "false", glui.Checked),
    #(glui.Checked, "true", glui.Unchecked),
  ], fn(example) {
    let #(state, wire, next) = example
    assert checkbox.is_checked(state) == { wire == "true" }
    assert checkbox.is_mixed(state) == { wire == "mixed" }
    let node = checkbox.root("all", state, False, identity)(button)
    assert attr(node, "id") == Some("all")
    assert attr(node, "role") == Some("checkbox")
    assert attr(node, "checked") == Some(wire)
    assert_activation(node, next)
  })
  assert_disabled(checkbox.root("all", glui.Mixed, True, identity)(button))
  let item = checkbox.root_bool("item", True, False, Some)(glui.text("Item"))
  assert attr(item, "checked") == Some("true")
  assert_activation(item, Some(False))
}

fn switches() {
  let label = glui.text("Sound")
  let off = switch.root("sound", False, False, identity)(label)
  assert attr(off, "id") == Some("sound")
  assert attr(off, "role") == Some("switch")
  assert attr(off, "checked") == Some("false")
  assert_activation(off, True)
  let enabled = switch.root("sound", True, False, identity)(label)
  assert attr(enabled, "checked") == Some("true")
  assert_activation(enabled, False)
  assert_disabled(switch.root("sound", True, True, identity)(label))
}

fn toggles() {
  let button = glui.button("Bold")
  let up = toggle.root("bold", False, False, identity)(button)
  assert attr(up, "id") == Some("bold")
  assert attr(up, "role") == Some("button")
  assert attr(up, "pressed") == Some("false")
  assert_activation(up, True)
  let down = toggle.root("bold", True, False, identity)(button)
  assert attr(down, "pressed") == Some("true")
  assert_activation(down, False)
  let mixed =
    toggle.root_state("bold", glui.Mixed, False, identity)(glui.button("Bold"))
  assert attr(mixed, "pressed") == Some("mixed")
  assert_activation(mixed, glui.Checked)
  assert_disabled(toggle.root("bold", True, True, identity)(button))
}

fn collapsibles() {
  let label = glui.text("Details")
  let trigger = collapsible.trigger("info", False, False, identity)(label)
  assert attr(trigger, "id") == Some("info-trigger")
  assert attr(trigger, "role") == Some("button")
  assert attr(trigger, "a11y_expanded") == Some("false")
  assert attr(trigger, "a11y_controls") == Some(collapsible.content_id("info"))
  assert_activation(trigger, True)
  let expanded = collapsible.trigger("info", True, False, identity)(label)
  assert attr(expanded, "a11y_expanded") == Some("true")
  assert_activation(expanded, False)
  assert_disabled(collapsible.trigger("info", False, True, identity)(label))

  let body = glui.text("More information")
  let region = collapsible.content_if_open("info", True, body)
  assert region == collapsible.content("info", True)(body)
  assert attr(region, "id") == Some("info-content")
  assert attr(region, "role") == Some("region")
  assert attr(region, "a11y_labelled_by") == Some(collapsible.trigger_id("info"))
  assert attr(region, "a11y_hidden") == None
  let hidden = collapsible.content("info", False)(body)
  assert attr(hidden, "a11y_hidden") == Some("true")
  assert collapsible.content_if_open("info", False, body) == glui.column([])
}
