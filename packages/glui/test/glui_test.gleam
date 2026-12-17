import gleam/list
import gleam/option.{None, Some}
import glui
import glui/anchor
import glui/assets
import glui/color
import glui/data
import glui/date
import glui/effect
import glui/gestures
import glui/internal/sub
import glui/json
import glui/markdown as md
import glui/motion as m
import glui/rows
import glui/style as s
import glui/theme
import glui/time
import glui/validation
import glui/window
import headless_test
import i18n_test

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
  assert doc
    == md.Document([
      md.Paragraph([md.Strong([md.Text("ab")]), md.Strong([md.Text("cd")])]),
    ])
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
  let left =
    anchor.placement(anchor.Left)
    |> anchor.align(anchor.Center)
    |> anchor.gap(0)
    |> anchor.padding(5)
    |> anchor.flip(False)
  expect_copy(copy(anchor.attach(node, anchor.Id("row,1"), left)), "anchor", [
    "left,center,0,5,false,true,id:row,1",
  ])
  let right =
    anchor.placement(anchor.Right)
    |> anchor.align(anchor.End)
    |> anchor.gap(3)
    |> anchor.padding(4)
    |> anchor.shift(False)
  expect_copy(copy(anchor.attach(node, anchor.Parent, right)), "anchor", [
    "right,end,3,4,true,false,parent",
  ])
  let top = anchor.placement(anchor.Top)
  expect_copy(copy(anchor.attach(node, anchor.Id("top"), top)), "anchor", [
    "top,start,8,8,true,true,id:top",
  ])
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
  let fields =
    glui.keyed_list(rows.items(edited), fn(row) { row.key }, fn(row) {
      glui.text(row.value)
    })
  assert keys(fields) == ["1", "2"]
  assert copy(fields) == [#("text", "updated"), #("text", "C")]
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

fn lifecycle() {
  let node = glui.OnClick(glui.Button("Close"), 1)
  let shown = glui.lifecycle(node, glui.Shown(0, glui.RespectSystem))
  let assert glui.WithLifecycle(
    glui.OnClick(_, Some(1)),
    glui.Shown(0, glui.RespectSystem),
  ) = glui.map(shown, Some)
  let leaving =
    glui.lifecycle(node, glui.Leaving(3, glui.ForceReduced, fn(g) { g + 10 }))
  let assert glui.WithLifecycle(
    glui.OnClick(_, Some(1)),
    glui.Leaving(3, glui.ForceReduced, done),
  ) = glui.map(leaving, Some)
  assert done(7) == Some(17)
}

pub fn main() {
  lifecycle()
  let curve = m.CubicBezier(0.25, 0.1, 0.25, 1.0)
  assert m.ease(curve, 0.0) == 0.0
  assert m.ease(curve, 1.0) == 1.0
  let mid = m.ease(curve, 0.5)
  assert mid >. 0.80240338 && mid <. 0.80240339
  assert m.ease(m.CubicBezier(-1.0, 0.0, 2.0, 1.0), 0.5) == 0.5
  let timing = m.Tween(120, curve)
  let properties = [m.Opacity, m.Scale]
  let initial = [
    m.opacity(0),
    m.scale(90),
    m.translate(0, 8),
    m.bg_token("panel"),
  ]
  let step = m.step(to: [m.opacity(100)], over: timing)
  let clip = m.clip(from: initial, steps: [step])
  assert step == m.Step([m.opacity(100)], timing)
  assert clip == m.Clip(initial, [step])
  assert s.transform_origin(s.AnchorOrigin) == s.TransformOrigin(s.AnchorOrigin)
  assert s.enter_from(initial, over: timing) == s.EnterFrom(initial, timing)
  assert s.exit_to(initial, over: timing) == s.ExitTo(initial, timing)
  assert s.animate(clip, playback: m.Once(2)) == s.Animate(clip, m.Once(2))
  assert s.flip(over: m.Spring(220)) == s.Flip(m.Spring(220))
  assert s.reveal(open: True, axis: s.Vertical, over: timing)
    == s.Reveal(True, s.Vertical, timing)
  assert s.reveal(open: False, axis: s.Horizontal, over: timing)
    == s.Reveal(False, s.Horizontal, timing)
  assert s.collapse(open: False, over: timing) == s.Collapse(False, timing)
  assert s.transition(m.Opacity, over: timing)
    == s.Transitions([m.Opacity], timing)
  assert s.transitions(properties, over: timing)
    == s.Transitions(properties, timing)
  assert s.transition_delay(properties, milliseconds: 40)
    == s.TransitionDelay(properties, 40)
  assert s.translate_inline(14) == s.Property("translate_inline", 14, 0, 0, 0)
  assert s.translate_percent(-100, 50)
    == s.Property("translate_percent", -100, 50, 0, 0)
  assert s.translate_inline_percent(-75)
    == s.Property("translate_inline_percent", -75, 0, 0, 0)
  assert m.translate_percent(100, 0) != m.translate(100, 0)
  assert m.translate_inline_percent(100) != m.translate_percent(100, 0)
  form_values()
  calendar_values()
  clock_and_color_values()
  native_assets()
  headless_test.run()
  i18n_test.run()
  data_state()
  markdown()
  desktop_commands()
  desktop_events()
  contrast()
  system_accent()
  live_regions()
  control_semantics()
  resize_handle()
  anchors()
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

fn data_state() {
  let ascending = data.next_sort(None, "name")
  assert data.next_sort(Some(ascending), "name")
    == data.Sort("name", data.Descending)
  assert data.next_sort(Some(ascending), "date")
    == data.Sort("date", data.Ascending)
  let last = data.page(23, 90, 10)
  assert last.index == 2
  assert data.page_items(last, fn(i) { i }) == [20, 21, 22]
  assert data.page(0, -1, 0) == data.Page(0, 0, 0, 0, 0)
  let roots = [data.TreeItem("a", "A", [data.TreeItem("b", "B", [])])]
  let assert [closed] = data.tree_nodes(roots, fn(_) { False })
  assert !closed.open
  let visible = data.tree_nodes(roots, fn(_) { True })
  let assert [parent, child] = visible
  assert parent.open && !child.open && child.depth == 1
  assert data.tree_key("ArrowLeft", child, visible, 1) == data.ChooseNode("a")
}

fn resize_handle() {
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
    | glui.WithLifecycle(child, _)
    | glui.OnClick(child, _)
    | glui.Handle(child, _, _, _) -> copy(child)
    glui.Column(children) | glui.Row(children) -> list.flat_map(children, copy)
    glui.Keyed(items) -> list.flat_map(items, fn(item) { copy(item.1()) })
    glui.Surface(_, _, _) -> []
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
