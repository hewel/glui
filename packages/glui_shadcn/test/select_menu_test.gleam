import base_test
import gleam/list
import gleam/option.{None, Some}
import glui.{
  type Node, Attribute, Column, Decorated, Handle, Keyed, Row, Styled, Text,
}
import glui/headless/collection.{Item}
import glui/headless/menu as h_menu
import glui/headless/menubar as h_menubar
import glui/headless/select as h_select
import glui/style as s
import glui_shadcn/avatar
import glui_shadcn/badge
import glui_shadcn/context_menu
import glui_shadcn/dropdown_menu as dropdown
import glui_shadcn/menubar
import glui_shadcn/select
import glui_shadcn/tokens as t

pub fn run() {
  selects()
  menus()
  context()
  bars()
}

fn identity(value: a) -> a {
  value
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

fn children(node: Node(msg)) -> List(Node(msg)) {
  case node {
    glui.WithLifecycle(child, _)
    | Decorated(child, _)
    | Handle(child, _, _, _)
    | Styled(child, _) -> children(child)
    Keyed(rows) -> list.map(rows, fn(row) { row.1() })
    Column(nodes) | Row(nodes) -> nodes
    _ -> panic as "Expected a container"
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

fn has_text(node: Node(msg), text: String) -> Bool {
  case node {
    glui.WithLifecycle(child, _)
    | Decorated(child, _)
    | Handle(child, _, _, _)
    | Styled(child, _) -> has_text(child, text)
    Column(nodes) | Row(nodes) -> list.any(nodes, has_text(_, text))
    Text(value) -> value == text
    _ -> False
  }
}

fn handler(node: Node(msg), event: String) {
  case node {
    Handle(_, name, _, send) if name == event -> Some(send)
    glui.WithLifecycle(child, _)
    | Decorated(child, _)
    | Handle(child, _, _, _)
    | Styled(child, _) -> handler(child, event)
    _ -> None
  }
}

fn selects() {
  let ada = Item("ada", "Ada", False)
  let ben = Item("ben", "Ben", True)
  let cy = Item("cy", "Cy", False)
  let items = collection.from_items([ada, ben, cy])
  let config = h_select.config("members", items, Some("ada"))
  let closed = h_select.connect(h_select.init(), config, identity)
  let assert [opener] = children(select.select(closed, "Choose"))
  assert has_text(opener, "Ada")
  base_test.assert_corners(opener, [s.corners_continuous()])
  base_test.assert_corners(
    select.trigger_with(
      closed,
      "Choose",
      select.Styles(..select.styles(), trigger: [s.corners_round()]),
    ),
    [s.corners_continuous(), s.corners_round()],
  )
  assert attr(opener, "a11y_expanded") == "false"
  assert select.content(closed, [select.item(closed, ada)]) == Column([])
  let empty =
    h_select.connect(
      h_select.init(),
      h_select.config("members", items, None),
      identity,
    )
  let placeholder = select.trigger(empty, "Choose")
  assert has_text(placeholder, "Choose")
  list.each([opener, placeholder], fn(trigger) {
    assert has_style(trigger, s.w_percent(100))
    let assert [value, _] = children(trigger)
    let assert [label] = children(value)
    assert has_style(label, s.align_left())
    assert has_style(label, s.truncate())
  })
  let #(open, _, _) = h_select.update(h_select.init(), h_select.Open, config)
  let #(preview, _, _) = h_select.update(open, h_select.Highlight("cy"), config)
  let parts = h_select.connect(preview, config, identity)
  let styles = select.styles()
  let member = [
    avatar.avatar(None, "A", "Ada", t.Sm),
    glui.text("Ada"),
    badge.badge("Admin"),
  ]
  let custom =
    glui.column([
      select.trigger_content(parts, member, styles),
      select.content(parts, [
        select.item_content(
          parts,
          ada,
          list.append(member, [glui.text("Team owner")]),
          styles,
        ),
        select.item_content(parts, ben, [glui.text("Unavailable")], styles),
        select.item(parts, cy),
      ]),
    ])
  let assert [custom_trigger, custom_panel] = children(custom)
  assert has_text(custom_trigger, "Admin")
  assert has_text(custom_panel, "Team owner")
  list.each([select.select(parts, "Choose"), custom], fn(view) {
    let assert [trigger, panel] = children(view)
    assert attr(trigger, "role") == "combobox"
    assert attr(panel, "role") == "listbox"
    assert attr(panel, "anchor_width") == "at_least"
    assert has_style(panel, s.scroll())
    let rows = case children(panel) {
      [options] -> {
        assert has_style(options, s.stretch())
        assert has_style(options, s.start())
        assert has_style(options, s.w_percent(100))
        children(options)
      }
      items -> items
    }
    let assert [selected, disabled, active] = rows
    assert attr(selected, "role") == "option"
    assert attr(selected, "selected") == "true"
    let assert [_, check] = children(selected)
    assert attr(check, "image") == "icon:check_small"
    assert attr(disabled, "disabled") == "true"
    assert !has_style(disabled, t.bg(t.Disabled))
    assert !has_style(
      disabled,
      s.disabled([t.bg(t.Disabled), t.text(t.DisabledInk)]),
    )
    assert has_style(
      disabled,
      s.disabled([t.text(t.DisabledInk), s.opacity(50)]),
    )
    assert handler(disabled, "click") == None
    assert attr(trigger, "a11y_active_descendant") == attr(active, "id")
    assert has_style(active, t.bg(t.Accent))
    assert !has_style(selected, t.bg(t.Accent))
    let assert Some(click) = handler(active, "click")
    assert click("") == #(h_select.Choose("cy"), True)
  })
}

fn menus() {
  let action = h_menu.action_item("copy", "Copy", False)
  let check = h_menu.checkbox_item_entry("tools", "Tools", glui.Mixed, False)
  let radio = h_menu.radio_item_entry("compact", "Compact", True, False)
  let sub = h_menu.sub_trigger_entry("more", "More", "extra", False)
  let config = h_menu.config("commands", [action, check, radio, sub])
  let closed = h_menu.connect(h_menu.init(), config, identity)
  let button = glui.button("Commands")
  let assert [trigger] = children(dropdown.menu(closed, button, []))
  assert attr(trigger, "a11y_has_popup") == "menu"
  assert dropdown.content(closed, []) == Column([])
  let #(open, _, _) = h_menu.update(h_menu.init(), h_menu.Open, config)
  let #(expanded, _, _) =
    h_menu.update(open, h_menu.OpenSubmenu("extra"), config)
  let parts = h_menu.connect(expanded, config, identity)
  let explicit = [
    dropdown.item(parts, action.item, Some("Ctrl+C")),
    dropdown.checkbox_item(parts, check.item, glui.Mixed, None),
    dropdown.radio_item(parts, radio.item, True, None),
    dropdown.sub_trigger(parts, sub.item, "extra"),
  ]
  assert has_text(glui.column(explicit), "Ctrl+C")
  list.each([explicit, dropdown.entries(parts)], fn(entries) {
    let assert [_, panel] = children(dropdown.menu(parts, button, entries))
    assert attr(panel, "role") == "menu"
    let assert [copy, tools, compact, more] = children(panel)
    assert attr(copy, "role") == "menuitem"
    assert attr(tools, "role") == "menuitemcheckbox"
    assert attr(tools, "checked") == "mixed"
    assert attr(compact, "role") == "menuitemradio"
    assert attr(compact, "checked") == "true"
    assert attr(more, "role") == "menuitem"
    assert attr(more, "a11y_expanded") == "true"
    assert has_style(more, t.bg(t.Accent))
  })
  let sub_config =
    h_menu.submenu_config("extra", h_menu.content_id(parts), [action])
  let initial = h_menu.connect(h_menu.init(), sub_config, identity)
  assert dropdown.sub_content(initial, []) == Column([])
  let #(state, _, _) = h_menu.update(h_menu.init(), h_menu.Open, sub_config)
  let child = h_menu.connect(state, sub_config, identity)
  let panel = dropdown.sub_content(child, dropdown.entries(child))
  assert attr(panel, "role") == "menu"
  assert attr(panel, "layer_parent") == h_menu.content_id(parts)
  assert h_menu.trigger_id(child) == h_menu.item_id(parts, "more")
}

fn context() {
  let config =
    h_menu.context_config("context", [h_menu.action_item("copy", "Copy", False)])
  let closed = h_menu.connect(h_menu.init(), config, identity)
  let trigger = context_menu.trigger(closed, glui.text("Selection"))
  let assert Some(show) = handler(trigger, "context_menu")
  let assert #(event, True) = show("28,71")
  assert event == h_menu.OpenAt(28, 71)
  assert context_menu.content(closed, []) == Column([])
  let #(open, _, _) = h_menu.update(h_menu.init(), event, config)
  let parts = h_menu.connect(open, config, identity)
  let panel =
    context_menu.content(parts, [
      context_menu.item(parts, Item("copy", "Copy", False), None),
    ])
  assert attr(panel, "role") == "menu"
  assert has_style(panel, s.absolute())
  assert has_style(panel, s.left(28))
  assert has_style(panel, s.top(71))
}

fn bars() {
  let file = Item("file", "File", False)
  let edit = Item("edit", "Edit", False)
  let config = h_menubar.config("main", collection.from_items([file, edit]))
  let #(state, _, _) =
    h_menubar.update(h_menubar.init(), h_menubar.OpenMenu("edit"), config)
  let parts = h_menubar.connect(state, config, identity)
  let bar =
    menubar.bar(parts, [
      menubar.trigger(parts, file),
      menubar.trigger_with(
        parts,
        edit,
        menubar.trigger_styles(state, edit, menubar.styles()),
      ),
    ])
  assert attr(bar, "role") == "menubar"
  assert attr(bar, "a11y_orientation") == "horizontal"
  assert attr(bar, "roving") == "true"
  let assert [first, second] = children(bar)
  assert attr(first, "a11y_expanded") == "false"
  assert attr(second, "a11y_expanded") == "true"
  assert !has_style(first, t.bg(t.Accent))
  assert has_style(second, t.bg(t.Accent))
}
