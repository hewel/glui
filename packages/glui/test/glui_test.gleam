import gleam/list
import gleam/option.{None, Some}
import gleam/string
import glui
import glui/anchor
import glui/assets
import glui/color
import glui/components as c
import glui/data
import glui/date
import glui/effect
import glui/forms
import glui/gestures
import glui/i18n
import glui/internal/sub
import glui/json
import glui/legacy/disclosure
import glui/legacy/menu
import glui/legacy/select
import glui/markdown as md
import glui/overlay
import glui/overlay/choices
import glui/rows
import glui/style as s
import glui/theme
import glui/time
import glui/validation
import glui/window
import headless_test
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
  expect_copy(copy(overlay.menu_bar(menus, closed, ignore)), "role", ["menubar"])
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
  let attrs = copy(md.view(doc))
  let blocks =
    md.Document([md.Quote([]), md.Fence("", [md.Text("x")]), md.Table([])])
  expect_copy(copy(md.view(blocks)), "role", ["blockquote", "code", "table"])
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
  assert clicks(md.view(links)) == []
  let opts = md.Options(False, Some(fn(url) { url }))
  let rendered = md.view_with(links, opts)
  assert clicks(rendered) == ["https://example.org"]
  let attrs = copy(rendered)
  assert list.contains(attrs, #("role", "link"))
  assert list.contains(attrs, #("selectable", "false"))
  assert list.contains(attrs, #("text", "inertunsafealt"))
  let huge =
    string.repeat("€", 24_000) <> "a" <> string.repeat("\u{301}", 26_000)
  let styled =
    list.repeat([md.Strong([md.Text("a")]), md.Emphasis([md.Text("b")])], 160)
    |> list.flatten
  let nodes =
    md.view(md.Document([md.Paragraph(styled), md.Paragraph([md.Text(huge)])]))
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

@external(erlang, "file", "read_file")
fn read_fixture(path: String) -> Result(String, Nil)

fn desktop_contract() {
  let assert Ok(source) = read_fixture("test/desktop_contract.json")
  let assert Ok(contract) = json.parse(source)
  fn(name) {
    let assert Ok(json.String(data)) = json.get(contract, name)
    data
  }
}

fn desktop_commands() {
  let golden = desktop_contract()
  let menu = [window.Menu("File", [window.MenuItem("new", "New", True)])]
  assert window.set_menu(menu) == effect.window("menu.set", golden("menu.set"))
  let tray = [window.MenuItem("quit", "Quit", False)]
  assert window.set_tray("Desk", tray)
    == effect.window("tray.set", golden("tray.set"))
  assert window.register_shortcut("show", "Show desk", "Ctrl+Alt+D")
    == effect.window("shortcut.register", golden("shortcut.register"))
}

fn desktop_events() {
  let golden = desktop_contract()
  let assert sub.Platform("display", display) =
    window.on_display(fn(result) { result })
  let assert sub.Platform("displays", displays) =
    window.on_displays(fn(result) { result })
  let monitor =
    window.Monitor(
      Some("Desk"),
      Some(-1920),
      Some(0),
      Some(1920),
      Some(1080),
      1.5,
      Some(60_000),
    )
  assert display(golden("display"))
    == Ok(window.Display(
      1.5,
      900,
      600,
      Some(-10),
      Some(20),
      True,
      "normal",
      Some(monitor),
    ))
  let unknown = window.Display(1.0, 800, 500, None, None, False, "normal", None)
  assert display(golden("null_display")) == Ok(unknown)
  assert display(golden("missing_display")) == Ok(unknown)
  let partial = window.Monitor(None, None, None, None, None, 2.0, None)
  assert displays(golden("displays")) == Ok([monitor, partial])
  assert displays("[{\"scale\":2}]") == Ok([partial])
  let base =
    "{\"scale\":1,\"width\":800,\"height\":500,\"position_supported\":false,\"mode\":\"normal\","
  list.each(
    [
      "\"x\":\"bad\"",
      "\"y\":false",
      "\"monitor\":[]",
      "\"monitor\":{\"scale\":\"bad\"}",
      "\"monitor\":{\"scale\":1,\"name\":42}",
      "\"monitor\":{\"scale\":1,\"width\":false}",
    ],
    fn(field) {
      assert display(base <> field <> "}") == Error(window.InvalidResponse)
    },
  )
  assert display("[]") == Error(window.InvalidResponse)
  assert displays("[null]") == Error(window.InvalidResponse)
  assert displays("[{\"scale\":1,\"refresh_millihertz\":\"60\"}]")
    == Error(window.InvalidResponse)
  let assert sub.Platform("shortcut_registered", registered) =
    window.on_shortcut_registered(fn(result) { result })
  assert registered(golden("shortcut_registered"))
    == Ok(window.Shortcut("show", "Ctrl+Alt+D"))
  let assert sub.Platform("shortcut_error", failed) =
    window.on_shortcut_error(fn(result) { result })
  assert failed(golden("shortcut_error"))
    == Ok(window.ShortcutError(
      "shortcut.register",
      "show",
      "permission_denied",
      "window command requires the global-shortcut permission",
    ))
  assert failed("{\"id\":\"show\"}") == Error(window.InvalidResponse)
  let assert sub.Platform("file_drop", drop) =
    window.on_file_drop(fn(result) { result })
  let assert Error(window.MalformedJson(reason)) = drop("[")
  assert reason != ""
  assert drop("[1]") == Error(window.InvalidResponse)
  assert drop("[\"a\",\"b\"]") == Ok(["a", "b"])
  assert drop(golden("file_drop")) == Ok(["/tmp/a\"b", "/tmp/雪\nline"])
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
  let placement = anchor.placement(anchor.Bottom)
  assert anchor.attach(node, anchor.Parent, placement)
    == {
      node
      |> glui.attr("anchor", "bottom,start,8,8,true,true,parent")
      |> glui.attr("anchor_width", "intrinsic")
      |> glui.attr("anchor_max_available_height", "false")
    }
  let matched =
    placement |> anchor.width(anchor.Match) |> anchor.max_available_height(True)
  assert anchor.attach(node, anchor.Id("row,1"), matched)
    == {
      node
      |> glui.attr("anchor", "bottom,start,8,8,true,true,id:row,1")
      |> glui.attr("anchor_width", "match")
      |> glui.attr("anchor_max_available_height", "true")
    }
  let wider = anchor.width(placement, anchor.AtLeast)
  expect_copy(copy(anchor.attach(node, anchor.Parent, wider)), "anchor_width", [
    "at_least",
  ])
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
  let picker =
    copy(c.select("pick", "Pick", "Choose", items, open, False, ignore))
  expect_copy(picker, "label", ["Pick"])
  expect_copy(picker, "description", ["Alpha"])
  expect_copy(picker, "anchor", [default])
  expect_copy(picker, "role", ["combobox", "listbox", "option"])
  expect_copy(picker, "a11y_expanded", ["true"])
  let surface = overlay.Surface("panel", "Tools", "Dismiss tools", 200, 120)
  let dismiss = overlay.Dismiss(Nil, Some(Nil), Nil)
  let dialog = copy(overlay.anchored_popover("help", p, surface, dismiss, []))
  expect_copy(dialog, "label", ["Dismiss tools"])
  expect_copy(dialog, "role", ["dialog"])
  expect_copy(dialog, "anchor", ["top,center,6,8,true,true,id:help"])
  let actions =
    copy(overlay.anchored_dropdown_menu(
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
  expect_copy(copy(glui.a11y_sort(node, "ascending")), "a11y_sort", [
    "ascending",
  ])
}

fn control_semantics() {
  let node = glui.button("Pick")
  let stop = fn(key) { #(key, True) }
  assert glui.listen_keys(node, [], stop) == node
  let assert glui.Handle(_, "key_down:ArrowLeft|Home", False, handle) =
    glui.listen_keys(node, ["ArrowLeft", "", "Home"], stop)
  assert handle("Home") == #("Home", True)
  assert copy(node |> glui.roving(True) |> glui.inert(False))
    == [
      #("inert", "false"),
      #("roving", "true"),
      #("button", "Pick"),
    ]
  let control =
    node
    |> glui.labelled_by(["title", "name"])
    |> glui.described_by(["hint", "error"])
    |> glui.controls(["list", "preview"])
    |> glui.active_descendant("item")
    |> glui.has_popup(glui.ListboxPopup)
    |> glui.expanded(True)
    |> glui.orientation(glui.Vertical)
    |> glui.set_size(12)
    |> glui.pos_in_set(2)
  assert copy(control)
    == [
      #("a11y_pos_in_set", "2"),
      #("a11y_set_size", "12"),
      #("a11y_orientation", "vertical"),
      #("a11y_expanded", "true"),
      #("a11y_has_popup", "listbox"),
      #("a11y_active_descendant", "item"),
      #("a11y_controls", "list preview"),
      #("a11y_described_by", "hint error"),
      #("a11y_labelled_by", "title name"),
      #("button", "Pick"),
    ]
  assert glui.checked_state(node, glui.Checked) == glui.checked(node, True)
  assert glui.checked_state(node, glui.Unchecked) == glui.checked(node, False)
  assert glui.checked_state(node, glui.Mixed)
    == glui.attr(node, "checked", "mixed")
  assert glui.pressed(node, glui.Mixed) == glui.attr(node, "pressed", "mixed")
  assert glui.has_popup(node, glui.NoPopup)
    == glui.attr(node, "a11y_has_popup", "none")
}

fn form_values() {
  let issues =
    validation.validate(" \t", [
      validation.Rule("name", fn(text) { validation.required(text, "Required") }),
      validation.Rule("other", fn(_) { None }),
      validation.Rule("name", fn(_) { Some("Too short") }),
    ])
  assert issues
    == [
      validation.Issue("name", "Required"),
      validation.Issue("name", "Too short"),
    ]
  assert validation.error_for(issues, "name") == Some("Required")
  assert validation.error_for(issues, "other") == None
  assert validation.required(" a ", "Required") == None

  let initial = rows.new(["A", "B"])
  let #(edited, key) = rows.append(rows.remove(initial, 0), "C")
  assert key == 2
  assert rows.set(edited, 0, "stale") == edited
  let edited = rows.set(edited, 1, "updated")
  assert rows.items(edited) == [rows.Row(1, "updated"), rows.Row(2, "C")]
  assert keys(forms.repeat(edited, fn(row) { glui.text(row.value) }))
    == ["1", "2"]
}

fn calendar_values() {
  let assert Ok(first) = date.parse("0001-01-01")
  let assert Ok(last) = date.parse("9999-12-31")
  assert date.weekday(first) == 0
  assert date.shift_day(first, -7) == first
  assert date.shift_day(last, 7) == last
  assert date.shift_month(first, -1) == first
  assert date.shift_month(last, 1) == last
  let assert Ok(leap) = date.new(2000, 2, 29)
  assert date.days_in_month(leap) == 29
  assert date.to_string(leap) == "2000-02-29"
  assert date.parse(date.to_string(leap)) == Ok(leap)
  assert date.to_string(date.shift_month(leap, 12)) == "2001-02-28"
  let march = date.shift_day(leap, 1)
  assert date.to_string(march) == "2000-03-01"
  assert date.shift_day(march, -1) == leap
  list.each(
    ["1900-02-29", "2024-04-31", "2024-2-09", "0000-01-01", "10000-01-01"],
    fn(text) {
      assert date.parse(text) == Error(Nil)
    },
  )
}

fn clock_and_color_values() {
  let assert Ok(midnight) = time.parse("00:00")
  let assert Ok(late) = time.new(23, 59)
  assert time.shift_minutes(late, 1) == midnight
  assert time.shift_minutes(midnight, -1441) == late
  assert time.to_string(late) == "23:59"
  assert time.parse_clock(time.clock(late)) == Ok(late)
  assert time.parse_clock(time.Clock("", "30")) == Error(Nil)
  list.each(["24:00", "00:60", "9:05", "12:3"], fn(text) {
    assert time.parse(text) == Error(Nil)
  })

  list.each([0, 0x00ab0f, 0xffffff], fn(rgb) {
    let assert Ok(value) = color.new(rgb)
    assert color.parse(color.to_string(value)) == Ok(value)
  })
  let assert Ok(value) = color.parse("#00aB0f")
  assert color.to_string(value) == "#00AB0F"
  assert color.rgb(color.from_rgb(-5, 171, 300)) == 0x00abff
  assert color.new(-1) == Error(Nil)
  assert color.new(0x1000000) == Error(Nil)
  list.each(["abcdef", "#abc", "#00112233", "#00GG00", "#123456 "], fn(text) {
    assert color.parse(text) == Error(Nil)
  })
}

fn native_assets() {
  let assert glui.Styled(image, styles) = assets.image("art/a.png", "Cover")
  expect_copy(copy(image), "image", ["asset:art/a.png"])
  expect_copy(copy(image), "role", ["img"])
  expect_copy(copy(image), "label", ["Cover"])
  assert list.contains(styles, s.w_percent(100))
  assert list.contains(styles, s.aspect(30, 13))
  let assert glui.Styled(icon, styles) =
    assets.icon(assets.ExternalLink, "Open")
  expect_copy(copy(icon), "image", ["icon:external_link"])
  expect_copy(copy(icon), "role", ["img"])
  expect_copy(copy(icon), "label", ["Open"])
  assert list.contains(styles, s.w(5)) && list.contains(styles, s.h(5))
  let decorative = copy(assets.icon(assets.CheckSmall, ""))
  expect_copy(decorative, "role", ["presentation"])
  expect_copy(decorative, "label", [""])
}

pub fn main() {
  form_values()
  calendar_values()
  clock_and_color_values()
  native_assets()
  headless_test.run()
  i18n_test.run()
  menu_bar()
  markdown()
  desktop_commands()
  desktop_events()
  contrast()
  system_accent()
  live_regions()
  control_semantics()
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
  let state = c.select_state(0)
  let picker = copy(c.select("s", "Color", "Choose", [], state, False, ignore))
  expect_copy(picker, "label", ["Color"])
  expect_copy(picker, "description", ["Choose"])
  expect_copy(picker, "text", ["Choose"])
  let toast = copy(c.toast(c.Info, "Saved", "Done", "close", "Dismiss", Nil))
  expect_copy(toast, "role", ["status"])
  expect_copy(toast, "label", ["Saved", "Dismiss"])
  expect_copy(toast, "description", ["Done"])
  let alert = copy(c.alert(c.Warning, "Warning", "Check"))
  expect_copy(alert, "role", ["alert"])
  expect_copy(alert, "label", ["Warning"])
  expect_copy(alert, "description", ["Check"])
  let brief =
    copy(
      glui.column([
        c.select("s", "Color", "", [], state, False, ignore),
        c.alert(c.Info, "Saved", ""),
        c.toast(c.Info, "Saved", "", "close", "Dismiss", Nil),
      ]),
    )
  assert !list.any(brief, fn(pair) { pair.0 == "description" })

  let crumbs = copy(c.breadcrumb("Path", [], "Home"))
  expect_copy(crumbs, "role", ["navigation"])
  expect_copy(crumbs, "label", ["Path"])
  assert !list.any(copy(c.breadcrumb("", [], "Home")), fn(pair) {
    pair.0 == "label"
  })

  let handle =
    copy(gestures.resize_handle(
      "width",
      "Panel",
      gestures.Horizontal,
      gestures.resize(150),
      gestures.Limits(20, 200),
      ignore,
    ))
  expect_copy(handle, "role", ["separator"])
  expect_copy(handle, "label", ["Panel"])
  expect_copy(handle, "a11y_value", ["150"])
  expect_copy(handle, "a11y_min", ["20"])
  expect_copy(handle, "a11y_max", ["200"])

  let grid =
    data.Grid(
      "g",
      "Empty grid",
      data.viewport(0, 0, 40, 20),
      [data.Column("name", "Name", 160, glui.text)],
      ["name"],
      Some(data.Sort("name", data.Ascending)),
      0,
      False,
      fn(_) { data.GridRow(data.Row("a", "A"), False) },
      ignore,
    )
  let attrs = copy(data.data_grid(grid))
  expect_copy(attrs, "role", ["rowgroup", "columnheader", "separator"])
  expect_copy(attrs, "label", ["Name"])
  expect_copy(attrs, "a11y_value", ["160"])
  expect_copy(attrs, "a11y_min", ["1"])
  expect_copy(attrs, "a11y_max", ["32767"])
  expect_copy(attrs, "a11y_sort", ["ascending"])
  let descending =
    data.Grid(..grid, sort: Some(data.Sort("name", data.Descending)))
  expect_copy(copy(data.data_grid(descending)), "a11y_sort", ["descending"])
  expect_copy(copy(data.data_grid(data.Grid(..grid, sort: None))), "a11y_sort", [
    "none",
  ])
  expect_copy(attrs, "text", ["Empty grid"])
  expect_copy(copy(data.table("t", "Empty table", [], [])), "text", [
    "Empty table",
  ])
  let tree = fn(empty) {
    data.tree_view("tree", empty, [], fn(_) { False }, None, ignore)
  }
  expect_copy(copy(tree("Empty tree")), "text", ["Empty tree"])
  let blank =
    copy(
      glui.column([
        data.table("t", "", [], []),
        tree(""),
        data.data_grid(data.Grid(..grid, empty: "", columns: [])),
      ]),
    )
  assert !list.any(blank, fn(pair) { pair.0 == "text" })

  let assert Ok(locale) = i18n.parse("en-u-nu-arab")
  let labels = data.PaginationLabels("分页", "首页", "上一页", "下一页", "末页")
  let pages =
    copy(data.pagination("p", locale, labels, data.page(25, 1, 10), ignore))
  expect_copy(pages, "role", ["navigation"])
  expect_copy(pages, "label", ["分页"])
  expect_copy(pages, "text", ["٢ / ٣"])
  expect_copy(pages, "button", ["首页", "上一页", "下一页", "末页"])
  let symbols =
    copy(data.pagination(
      "p",
      i18n.en(),
      data.pagination_symbols(),
      data.page(0, 0, 10),
      ignore,
    ))
  expect_copy(symbols, "text", ["0 / 0"])
  expect_copy(symbols, "button", ["«", "‹", "›", "»"])
  assert !list.contains(symbols, #("label", ""))

  let options =
    list.map(["A", "B", "C", "D", "E"], fn(id) { c.Choice(id, id, id, False) })
  let actions = forms.LookupActions(ignore, ignore, Nil, Nil)
  let lookup = forms.lookup("", True)
  list.each(
    [
      forms.combo_box(
        "b",
        "Find",
        "",
        "",
        lookup,
        options,
        actions,
        invalid: False,
      ),
      forms.auto_complete(
        "a",
        "Find",
        "",
        "",
        lookup,
        options,
        actions,
        invalid: False,
      ),
    ],
    fn(control) {
      let attrs = copy(control)
      expect_copy(attrs, "button", ["‹", "›"])
      expect_copy(attrs, "text", ["1–4 / 5"])
    },
  )
  expect_copy(
    copy(forms.repeat(rows.new(["Item"]), fn(row) { glui.text(row.value) })),
    "text",
    ["Item"],
  )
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
