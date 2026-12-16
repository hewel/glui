import gleam/bit_array
import gleam/list
import gleam/option.{None, Some}
import gleam/string
import glui
import glui/components as c
import glui/data
import glui/effect
import glui/forms
import glui/gestures
import glui/headless/disclosure
import glui/headless/menu
import glui/headless/select
import glui/i18n
import glui/internal/sub
import glui/markdown as md
import glui/overlay
import glui/overlay/choices
import glui/theme
import glui/window
import i18n_test

fn menu_bar() {
  let file = window.Menu("File", [window.MenuItem("new", "New", True)])
  let edit =
    window.Menu("Edit", [
      window.MenuItem("undo", "Undo", False),
      window.MenuItem("cut", "Cut", True),
      window.MenuItem("copy", "Copy", False),
      window.MenuItem("paste", "Paste", True),
      window.MenuItem("redo", "Redo", False),
    ])
  let menus = [file, edit]
  let closed = menu.menu_bar("bar", "editor")
  let step = fn(state, key) { menu.menu_bar_key(state, menus, key).state }
  let active = step(closed, "F10")
  assert step(closed, "Alt") == active
  assert active.active == Some(0) && !active.open
  assert menu.menu_bar_hover(active, 1, edit).action == menu.Ignore
  let last = step(active, "ArrowLeft")
  assert last.active == Some(1)
  assert step(last, "ArrowRight") == active
  let open = step(last, "ArrowDown")
  assert open.highlighted == Some("cut")
  let bottom = step(open, "End")
  assert bottom.highlighted == Some("paste")
  assert step(open, "ArrowDown") == bottom
  assert step(open, "ArrowUp") == bottom
  assert step(bottom, "Home") == open
  let switched = step(open, "ArrowRight")
  assert switched.open && switched.highlighted == Some("new")
  assert menu.menu_bar_hover(switched, 1, edit).state == open
  list.each(["Enter", "Space"], fn(key) {
    let update = menu.menu_bar_key(open, menus, key)
    assert update == menu.MenuBarUpdate(closed, menu.Activate("cut"))
    assert overlay.menu_bar_effect(update, fn(id) { id })
      == effect.batch([effect.focus("editor"), effect.send("cut")])
  })
  let escape = menu.menu_bar_key(open, menus, "Escape")
  assert escape.state == closed
  assert overlay.menu_bar_effect(escape, fn(id) { id })
    == effect.focus("editor")
  let disabled = [
    file,
    window.Menu("Edit", [window.MenuItem("cut", "Cut", False)]),
  ]
  assert menu.menu_bar_key(open, disabled, "Enter").action == menu.Ignore
}

fn markdown() {
  let assert Ok(doc) =
    md.decode(
      "[[\"paragraph\",\"\",[[\"strong\",\"\",[[\"text\",\"ab\",[]]]],[\"strong\",\"\",[[\"text\",\"cd\",[]]]]]]]",
    )
  let assert Error(md.MalformedJson(reason)) = md.decode("[")
  assert reason != ""
  assert md.decode("{}") == Error(md.InvalidDocument)
  assert md.decode("[[\"heading\",\"7\",[]]]") == Error(md.InvalidHeading)
  assert md.decode("[[\"ol\",\"bad\",[]]]") == Error(md.InvalidList)
  assert md.decode("[[\"text\",1,[]]]") == Error(md.InvalidElement)
  assert md.decode("[[\"unknown\",\"\",[]]]") == Error(md.InvalidElement)
  let en = i18n.default()
  let attrs = copy(md.view(en, doc))
  assert list.contains(attrs, #("spans", "v1;4,b"))
  assert list.contains(attrs, #("selectable", "true"))
  let links =
    md.Document([
      md.Paragraph([
        md.Link("https://example.org", [md.Text("visit")]),
        md.Link("", [md.Text("inert")]),
        md.Link("javascript:x", [md.Text("unsafe")]),
        md.Image([md.Text("alt")]),
      ]),
    ])
  assert clicks(md.view(en, links)) == []
  let assert Ok(images) =
    i18n.catalog(i18n.en(), [
      #("glui-markdown.image", i18n.Pattern("Picture ({title})")),
    ])
  let opts =
    md.Options(i18n.with_overlay(en, images), False, Some(fn(url) { url }))
  let rendered = md.view_with(links, opts)
  assert clicks(rendered) == ["https://example.org"]
  let attrs = copy(rendered)
  assert list.contains(attrs, #("role", "link"))
  assert list.contains(attrs, #("selectable", "false"))
  assert list.contains(attrs, #("text", "inertunsafePicture (alt)"))
  let huge =
    string.repeat("€", 24_000) <> "a" <> string.repeat("\u{301}", 26_000)
  let styled =
    list.repeat([md.Strong([md.Text("a")]), md.Emphasis([md.Text("b")])], 160)
    |> list.flatten
  let nodes =
    md.view(
      en,
      md.Document([md.Paragraph(styled), md.Paragraph([md.Text(huge)])]),
    )
    |> copy
  let spans =
    list.filter_map(nodes, fn(pair) {
      case pair {
        #("spans", data) -> Ok(data)
        _ -> Error(Nil)
      }
    })
  let texts =
    list.filter_map(nodes, fn(pair) {
      case pair {
        #("text", text) -> Ok(text)
        _ -> Error(Nil)
      }
    })
  assert string.concat(texts) == string.repeat("ab", 160) <> huge
  assert list.length(spans) >= 4
  let assert Ok(chunks) = list.strict_zip(spans, texts)
  list.each(chunks, fn(pair) {
    assert list.length(string.split(pair.0, ";")) - 1 < 256
    assert string.code_unit_size(pair.0) < 32_768
    assert string.code_unit_size(pair.1) < 65_536
  })
}

fn clicks(node: glui.Node(String)) {
  case node {
    glui.OnClick(_, url) -> [url]
    glui.Styled(child, _)
    | glui.Decorated(child, _)
    | glui.Handle(child, _, _, _) -> clicks(child)
    glui.Column(children) | glui.Row(children) ->
      list.flat_map(children, clicks)
    _ -> []
  }
}

fn desktop_events() {
  let assert sub.Platform("file_drop", drop) =
    window.on_file_drop(fn(result) { result })
  let assert Error(window.MalformedJson(reason)) = drop("[")
  assert reason != ""
  assert drop("[1]") == Error(window.InvalidResponse)
  assert drop("[\"a\",\"b\"]") == Ok(["a", "b"])
}

fn contrast() {
  let node = glui.text("sample")
  expect_copy(copy(theme.high_contrast(node, True)), "contrast", ["high"])
  expect_copy(copy(theme.high_contrast(node, False)), "contrast", ["normal"])
  let assert sub.Platform("contrast", decode) =
    theme.system_contrast(fn(enabled) { enabled })
  assert decode("high")
  assert !decode("normal")
}

fn system_accent() {
  let assert sub.Platform("accent", decode) =
    theme.system_accent(fn(rgb) { rgb })
  assert decode("#235f50") == Some(0x235f50)
  assert decode("#000000") == Some(0)
  list.each(["", "235f50", "#abc", "#1234567", "#+12345", "#gggggg"], fn(value) {
    assert decode(value) == None
  })
}

fn anchors() {
  let node = glui.text("hint")
  let p = overlay.placement(overlay.Bottom)
  assert p == overlay.Placement(overlay.Bottom, overlay.Start, 8, 8, True, True)
  assert overlay.anchor_parent(node, p)
    == glui.attr(node, "anchor", "bottom,start,8,8,true,true,parent")
  assert overlay.anchor_to(
      node,
      "row,1",
      overlay.Placement(overlay.Left, overlay.AlignCenter, 0, 5, False, True),
    )
    == glui.attr(node, "anchor", "left,center,0,5,false,true,id:row,1")
  assert overlay.anchor_parent(
      node,
      overlay.Placement(overlay.Right, overlay.End, 3, 4, True, False),
    )
    == glui.attr(node, "anchor", "right,end,3,4,true,false,parent")
  assert overlay.anchor_to(node, "top", overlay.placement(overlay.Top))
    == glui.attr(node, "anchor", "top,start,8,8,true,true,id:top")
}

fn overlay_controls() {
  let items = [
    c.Choice("x", 0, "Unavailable", True),
    c.Choice("a", 1, "Alpha", False),
    c.Choice("b", 2, "Beta", True),
    c.Choice("c", 3, "Gamma", False),
    c.Choice("y", 4, "Unavailable", True),
  ]
  let enabled =
    select.enabled(items, fn(item) { item.disabled }, fn(item) { item.value })
  let closed = c.select_state(1)
  let open = select.toggle(closed, enabled)
  assert select.toggle(open, enabled) == closed
  assert select.key(closed, enabled, "Space") == #(open, True)
  let assert #(last, True) = select.key(open, enabled, "ArrowDown")
  assert last.cursor == 3
  assert select.key(open, enabled, "End") == #(last, True)
  assert select.key(last, enabled, "Home") == #(open, True)
  assert select.key(last, enabled, "ArrowUp") == #(open, True)
  assert select.key(last, enabled, "Escape") == #(closed, True)
  assert select.key(last, enabled, "Tab") == #(closed, False)
  assert select.key(last, [1], "Enter") == #(closed, True)
  assert select.open(closed, []) == closed
  list.each(["Enter", "Space"], fn(key) {
    assert select.key(last, enabled, key) == #(select.init(3), True)
    assert menu.key(items, Some("a"), key) == menu.Activate(1)
    assert menu.key(items, Some("b"), key) == menu.Ignore
  })
  assert menu.key(items, Some("a"), "ArrowDown") == menu.Focus("c")
  assert menu.key(items, Some("c"), "ArrowUp") == menu.Focus("a")
  assert menu.key(items, Some("c"), "ArrowDown") == menu.Focus("a")
  assert menu.key(items, None, "End") == menu.Focus("c")
  assert menu.key(items, None, "Home") == menu.Focus("a")
  list.each(["Escape", "Tab", "Shift+Tab"], fn(key) {
    assert menu.key(items, None, key) == menu.Dismiss
  })
  let lookup = choices.lookup("  MMa ", False)
  let assert Some(#(active, True)) =
    choices.lookup_key(lookup, items, [], "ArrowDown")
  assert active.active == Some("c")
  assert choices.lookup_key(
      active,
      items,
      choices.matching(items, active.text),
      "Escape",
    )
    == Some(#(lookup, True))

  let focused = disclosure.tooltip(c.tooltip_state(), disclosure.Focus(True))
  let hovered = disclosure.tooltip(focused, disclosure.Hover(True))
  assert disclosure.visible(disclosure.tooltip(hovered, disclosure.Focus(False)))
  let dismissed = disclosure.tooltip(hovered, disclosure.Dismiss)
  assert !disclosure.visible(disclosure.tooltip(
    dismissed,
    disclosure.Hover(False),
  ))
  assert disclosure.visible(disclosure.tooltip(
    dismissed,
    disclosure.Focus(True),
  ))
  let pop = disclosure.Popover
  assert disclosure.transition(pop, False, disclosure.Open)
  assert disclosure.transition(pop, True, disclosure.Key("Tab"))
  assert !disclosure.transition(pop, True, disclosure.Key("Escape"))
  assert !disclosure.transition(pop, True, disclosure.Close)

  let trigger = glui.button("Help")
  let default = "bottom,start,8,8,true,true,parent"
  let hint = copy(c.tooltip(trigger, "Hint", focused, ignore))
  expect_copy(hint, "anchor", [default])
  expect_copy(hint, "role", ["tooltip"])
  assert !list.contains(copy(c.tooltip(trigger, "Hint", dismissed, ignore)), #(
    "role",
    "tooltip",
  ))
  let p = overlay.Placement(overlay.Top, overlay.AlignCenter, 6, 8, True, True)
  expect_copy(
    copy(overlay.tooltip_with_placement(trigger, "Hint", focused, ignore, p)),
    "anchor",
    ["top,center,6,8,true,true,parent"],
  )
  let t = i18n.default()
  let picker = copy(c.select(t, "pick", "Pick", items, open, False, ignore))
  expect_copy(picker, "anchor", [default])
  expect_copy(picker, "role", ["combobox", "listbox", "option"])
  expect_copy(picker, "a11y_expanded", ["true"])
  let surface = overlay.Surface("panel", "Tools", 200, 120)
  let dismiss = overlay.Dismiss(Nil, Some(Nil), Nil)
  let dialog =
    copy(overlay.anchored_popover(t, "help", p, surface, dismiss, []))
  expect_copy(dialog, "role", ["dialog"])
  expect_copy(dialog, "anchor", ["top,center,6,8,true,true,id:help"])
  let actions =
    copy(overlay.anchored_dropdown_menu(
      t,
      "tools",
      p,
      surface,
      dismiss,
      items,
      ignore,
      ignore,
    ))
  expect_copy(actions, "role", ["menu", "menuitem"])
  expect_copy(actions, "anchor", ["top,center,6,8,true,true,id:tools"])
  assert overlay.place(overlay.Viewport(100, 80), overlay.At(99, 79), 200, 120)
    == overlay.Rect(8, 8, 84, 64)
}

fn live_regions() {
  let node = glui.text("Saved")
  let status = node |> glui.a11y_live("polite") |> glui.a11y_atomic(True)
  expect_copy(copy(status), "a11y_live", ["polite"])
  expect_copy(copy(status), "a11y_atomic", ["true"])
  expect_copy(copy(glui.a11y_atomic(node, False)), "a11y_atomic", ["false"])
  expect_copy(copy(glui.a11y_sort(node, "ascending")), "a11y_sort", ["ascending"])
}

pub fn main() {
  i18n_test.run()
  menu_bar()
  markdown()
  desktop_events()
  contrast()
  system_accent()
  live_regions()
  localization()
  anchors()
  overlay_controls()
  let scroll = effect.scroll_to("list", x: -10, y: 120)
  let reveal = effect.scroll_into_view("row")
  assert effect.map(scroll, fn(_: Int) { "mapped" })
    == effect.scroll_to("list", x: -10, y: 120)
  assert effect.map(reveal, fn(_: Int) { "mapped" })
    == effect.scroll_into_view("row")
  assert scroll != effect.scroll_to("list", x: 120, y: -10)
  assert reveal != effect.scroll_into_view("other")
  let rows = [#("a", 10), #("b", 20), #("c", 30)]
  let window = data.variable_viewport(rows, 13, 17)
  // b is clipped by three pixels; c starts exactly at the bottom edge.
  assert data.variable_visible(window) == #(1, 2)
  assert data.variable_visible(data.variable_scroll(window, 1)) == #(1, 3)
  assert data.variable_visible(data.variable_scroll(window, -4)) == #(0, 2)
  assert data.variable_visible(data.variable_scroll(window, 100)) == #(2, 3)
  assert data.variable_visible(data.variable_viewport([], 50, 10)) == #(0, 0)
  assert data.variable_visible(data.variable_viewport(rows, 10, 0)) == #(1, 1)

  let anchor = fn(items) {
    data.anchor_scroll(window, data.variable_viewport(items, 0, 17))
  }
  let prepended = anchor([#("before", 7), ..rows])
  assert data.variable_offset(prepended) == 20
  assert data.variable_visible(prepended) == #(2, 3)
  assert data.variable_offset(data.anchor_scroll(prepended, window)) == 13
  assert data.variable_offset(anchor([#("b", 20), #("c", 30)])) == 3
  assert data.variable_offset(anchor([#("a", 24), #("b", 20), #("c", 30)]))
    == 27
  assert data.variable_offset(anchor([#("a", 4), #("b", 20), #("c", 30)])) == 7
  assert data.variable_offset(anchor([#("a", 10), #("c", 30)])) == 13
  assert data.variable_offset(anchor([#("a", 10), #("b", 10)])) == 3

  let render = fn(_) { glui.text("same") }
  let wheel = fn(_) { Nil }
  let fixed = data.viewport(3, 0, 20, 10)
  let shifted = data.scroll(fixed, 10)
  assert keys(data.virtual_list("list", fixed, render, wheel)) == ["0", "1"]
  assert keys(data.virtual_list("list", shifted, render, wheel)) == ["1", "2"]
  let key = fn(i) {
    case i {
      1 -> "001"
      _ -> "1"
    }
  }
  assert keys(data.keyed_virtual_list("list", shifted, key, render, wheel))
    == ["001", "1"]
  assert keys(data.variable_virtual_list("list", prepended, render, wheel))
    == ["b"]
}

fn localization() {
  let en = i18n.default()
  let assert Ok(locale) = i18n.parse("en-u-nu-arab")
  let assert Ok(overrides) =
    i18n.catalog(locale, [
      #("glui-select.placeholder", i18n.Pattern("Choose")),
      #("glui-select.value", i18n.Pattern("{value} ({title})")),
      #("glui-data.sort-descending", i18n.Pattern("Descending: {title}")),
      #("glui-notification.announcement", i18n.Pattern("{message} ({title})")),
      #("glui-overlay.close", i18n.Pattern("Dismiss {title}")),
      #("glui-lookup.range", i18n.Pattern("{start} to {end} of {total}")),
      #("glui-resize.value", i18n.Pattern("{value} px ({title})")),
    ])
  let custom = i18n.with_overlay(i18n.for_locale(locale), overrides)
  let state = c.select_state(0)
  let select = c.select(custom, "s", "Color", [], state, False, ignore)
  assert list.contains(copy(select), #("label", "Choose (Color)"))

  let grid =
    data.Grid(
      "g",
      data.viewport(0, 0, 40, 20),
      [data.Column("name", "Name", 160, glui.text)],
      ["name"],
      Some(data.Sort("name", data.Ascending)),
      0,
      False,
      fn(_) { data.GridRow(data.Row("a", "A"), False) },
      fn(_) { Nil },
    )
  let page = data.page(25, 1, 10)
  let viewport = overlay.Viewport(640, 480)
  let surface = overlay.Surface("d", "Settings", 300, 200)
  let dismiss = overlay.Dismiss(Nil, None, Nil)
  let options =
    list.map(["A", "B", "C", "D", "E"], fn(id) { c.Choice(id, id, id, False) })
  let actions = forms.LookupActions(fn(_) { Nil }, fn(_) { Nil }, Nil, Nil)
  let lookup = forms.lookup("", True)
  let defaults =
    copy(
      glui.column([
        data.data_grid(en, grid),
        data.pagination(en, "p", page, ignore),
        data.tree_view(en, "t", [], fn(_) { False }, None, ignore),
        c.breadcrumb(en, [], "Home"),
        c.toast(en, c.Info, "Saved", "Done", "close", Nil),
        overlay.dialog(en, viewport, surface, dismiss, []),
        c.select(en, "s", "Color", [], state, False, ignore),
        forms.repeat(forms.rows(["Item"]), fn(row) { glui.text(row.value) }),
        forms.combo_box(
          en,
          "b",
          "Find",
          "",
          "",
          lookup,
          options,
          actions,
          invalid: False,
        ),
      ]),
    )
  list.each(defaults, fn(item) {
    let text = string.replace(item.1, "–", "-")
    assert bit_array.byte_size(bit_array.from_string(text))
      == string.length(text)
  })
  expect_copy(defaults, "label", [
    "Select",
    "Name, ascending, toggle sort",
    "Resize Name column using the left and right arrow keys",
    "Data rows",
    "Pagination",
    "Breadcrumb navigation",
    "Saved. Done",
    "Close notification",
    "Close Settings",
    "Color: Please select",
  ])
  expect_copy(defaults, "text", [
    "No records",
    "No folders",
    "Please select",
    "2 / 3",
    "1–4 / 5",
    "Item",
  ])
  expect_copy(defaults, "button", [
    "First page",
    "Previous page",
    "Next page",
    "Last page",
    "Previous group",
    "Next group",
  ])

  let localized =
    copy(
      glui.column([
        data.data_grid(
          custom,
          data.Grid(..grid, sort: Some(data.Sort("name", data.Descending))),
        ),
        data.pagination(custom, "p", page, ignore),
        c.alert(custom, c.Info, "Saved", "Done"),
        overlay.dialog(custom, viewport, surface, dismiss, []),
        gestures.resize_handle(
          custom,
          "width",
          "Panel",
          gestures.Horizontal,
          gestures.resize(150),
          gestures.Limits(0, 120),
          ignore,
        ),
        forms.auto_complete(
          custom,
          "b",
          "Find",
          "",
          "",
          lookup,
          options,
          actions,
          invalid: False,
        ),
      ]),
    )
  expect_copy(localized, "label", [
    "Descending: Name",
    "Done (Saved)",
    "Dismiss Settings",
    "١٢٠ px (Panel)",
  ])
  expect_copy(localized, "text", ["٢ / ٣", "١ to ٤ of ٥", "No records"])
}

fn ignore(_: a) -> Nil {
  Nil
}

fn expect_copy(actual, kind, expected) {
  list.each(expected, fn(value) {
    assert list.contains(actual, #(kind, value))
  })
}

fn copy(node: glui.Node(msg)) -> List(#(String, String)) {
  case node {
    glui.Text(value) -> [#("text", value)]
    glui.Button(value) -> [#("button", value)]
    glui.Input(_, _, _, _) -> []
    glui.Decorated(child, glui.Attribute(key, value)) -> [
      #(key, value),
      ..copy(child)
    ]
    glui.Styled(child, _)
    | glui.OnClick(child, _)
    | glui.Handle(child, _, _, _) -> copy(child)
    glui.Column(children) | glui.Row(children) -> list.flat_map(children, copy)
    glui.Keyed(items) -> list.flat_map(items, fn(item) { copy(item.1()) })
  }
}

// Look through presentation and event wrappers to observe the mounted row keys.
fn keys(node: glui.Node(msg)) -> List(String) {
  case node {
    glui.Decorated(child, _)
    | glui.Styled(child, _)
    | glui.Handle(child, _, _, _)
    | glui.Column([child, ..]) -> keys(child)
    glui.Keyed(items) -> list.map(items, fn(item) { item.0 })
    _ -> panic as "expected keyed rows"
  }
}
