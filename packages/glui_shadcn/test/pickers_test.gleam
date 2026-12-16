import base_test
import gleam/list
import gleam/option.{Some}
import gleam/string
import glui.{type Node, Attribute, Column, Decorated, Handle, Row, Styled}
import glui/color
import glui/date
import glui/headless/popover
import glui/style as s
import glui/time
import glui_shadcn/calendar
import glui_shadcn/color_picker
import glui_shadcn/date_picker
import glui_shadcn/time_picker

pub fn run() {
  calendars()
  dates()
  times()
  colors()
}

fn identity(x: a) -> a {
  x
}

fn base(node: Node(msg)) -> Node(msg) {
  case node {
    glui.WithLifecycle(child, _)
    | Styled(child, _)
    | Decorated(child, _)
    | Handle(child, _, _, _)
    | glui.OnClick(child, _) -> base(child)
    _ -> node
  }
}

fn children(node: Node(msg)) -> List(Node(msg)) {
  case base(node) {
    Row(items) | Column(items) -> items
    _ -> panic as "Expected a container"
  }
}

fn attr(node: Node(msg), name: String) -> String {
  case node {
    Decorated(_, Attribute(key, value)) if key == name -> value
    glui.WithLifecycle(child, _)
    | Styled(child, _)
    | Decorated(child, _)
    | Handle(child, _, _, _)
    | glui.OnClick(child, _) -> attr(child, name)
    _ -> ""
  }
}

fn key(node: Node(msg), chord: String) -> msg {
  let assert Handle(_, "key_down:" <> keys, False, send) = node
  assert list.contains(string.split(keys, "|"), chord)
  let assert #(message, True) = send(chord)
  message
}

fn day(text: String) -> date.Date {
  let assert Ok(value) = date.parse(text)
  value
}

fn calendars() {
  list.each([#("2024-02-01", 29), #("2025-02-01", 28)], fn(example) {
    let #(iso, count) = example
    let view = calendar.calendar("cal", "Day", day(iso), identity)
    let assert Styled(_, root) = view
    assert list.contains(root, s.stretch())
    assert list.contains(root, s.w_px(276))
    let assert [_, weekdays, grid] = children(view)
    let assert Styled(_, labels) = weekdays
    let assert Handle(Styled(_, days), _, _, _) = grid
    list.each([labels, days], fn(styles) {
      assert list.contains(styles, s.w_percent(100))
      assert list.contains(styles, s.grid(7))
      assert list.contains(styles, s.gap_x(1))
    })
    assert list.contains(days, s.gap_y(1))
    assert list.length(children(weekdays)) == 7
    assert attr(grid, "role") == "grid"
    assert attr(grid, "roving") == "true"
    let cells = children(grid)
    assert list.length(cells) == 42
    list.each(cells, fn(cell) {
      let assert Styled(_, paint) = cell
      base_test.assert_corners(cell, [s.corners_continuous()])
      assert list.contains(paint, s.w_percent(100))
      assert list.contains(paint, s.h_px(36))
    })
    assert list.count(cells, fn(cell) {
        string.starts_with(attr(cell, "label"), date.month_text(day(iso)))
      })
      == count
    let assert [active] =
      list.filter(cells, fn(cell) { attr(cell, "tab_index") == "0" })
    assert attr(active, "label") == iso
  })
  let assert [_, _, grid] =
    children(date_picker.inline("cal", "Day", day("2024-02-29"), identity))
  list.each(
    [
      #("ArrowLeft", "2024-02-28"),
      #("ArrowRight", "2024-03-01"),
      #("ArrowUp", "2024-02-22"),
      #("ArrowDown", "2024-03-07"),
      #("Home", "2024-02-26"),
      #("End", "2024-03-03"),
      #("PageUp", "2024-01-29"),
      #("PageDown", "2024-03-29"),
    ],
    fn(move) {
      let #(chord, expected) = move
      assert key(grid, chord) == day(expected)
    },
  )
  let low = day("2024-02-27")
  let high = day("2024-03-02")
  let assert [header, _, limited] =
    children(calendar.calendar_with(
      "cal",
      "Day",
      day("2024-02-29"),
      Some(low),
      Some(high),
      identity,
      calendar.Styles(..calendar.styles(), day: [s.corners_round()]),
    ))
  list.each(children(limited), fn(cell) {
    base_test.assert_corners(cell, [s.corners_continuous(), s.corners_round()])
  })
  assert key(limited, "ArrowUp") == low
  assert key(limited, "PageUp") == low
  assert key(limited, "ArrowDown") == high
  assert key(limited, "PageDown") == high
  let assert [_, _, next] = children(header)
  let assert Styled(Decorated(Styled(Handle(_, "click", _, advance), _), _), _) =
    next
  assert advance("").0 == high
  let assert [before, first, second] =
    list.filter(children(limited), fn(cell) {
      list.contains(
        ["2024-02-26", "2024-02-27", "2024-02-28"],
        attr(cell, "label"),
      )
    })
  assert attr(before, "disabled") == "true"
  assert attr(first, "disabled") == "false"
  let assert Styled(glui.OnClick(_, picked), _) = second
  assert picked == day("2024-02-28")
}

fn dates() {
  let render = fn(open) {
    let parts =
      popover.connect(popover.init(open), popover.config("pop"), fn(_) {
        "toggle"
      })
    date_picker.date_picker(
      parts,
      "date",
      "Arrival",
      day("2024-02-29"),
      date.to_string,
    )
  }
  let assert [trigger] = children(render(False))
  let assert [icon, glui.Text("2024-02-29")] = children(trigger)
  assert attr(icon, "image") == "icon:calendar"
  let assert [_, dialog] = children(render(True))
  assert attr(dialog, "role") == "dialog"
  let assert [body] = children(dialog)
  let assert [_, _, grid] = children(body)
  assert attr(grid, "role") == "grid"
  assert key(grid, "ArrowRight") == "2024-03-01"
}

fn times() {
  let assert Ok(value) = time.parse("09:00")
  let assert Ok(noon) = time.parse("12:00")
  let render = fn(disabled) {
    time_picker.time_picker(
      "time",
      "Start",
      value,
      [value, noon],
      disabled,
      time.to_string,
    )
  }
  let assert [controls, pills] = children(render(False))
  let assert [hour, _, minute] = children(controls)
  let assert glui.Input("09", _, edit_hour, _) = base(hour)
  let assert glui.Input("00", _, edit_minute, _) = base(minute)
  assert edit_hour("24") == "23:00"
  assert edit_hour("-1") == "00:00"
  assert edit_minute("60") == "09:59"
  assert edit_minute("-1") == "09:00"
  assert key(hour, "ArrowUp") == "10:00"
  assert key(minute, "ArrowDown") == "09:00"
  assert key(minute, "ArrowUp") == "09:01"
  let assert [first, second] = children(pills)
  assert attr(first, "selected") == "true"
  let assert Decorated(Styled(Handle(_, "click", _, choose), _), _) = second
  assert choose("").0 == "12:00"
  let assert [controls, pills] = children(render(True))
  let assert [hour, _, minute] = children(controls)
  list.each([hour, minute, ..children(pills)], fn(node) {
    assert attr(node, "disabled") == "true"
  })
  let assert [_] =
    children(time_picker.time_picker("t", "Time", noon, [], False, identity))
  Nil
}

fn colors() {
  let assert Ok(value) = color.new(0x00AABB)
  let assert Ok(red) = color.new(0xFF0000)
  let assert [header, palette] =
    children(color_picker.color_picker(
      "c",
      "Ink",
      value,
      [value, red],
      False,
      identity,
    ))
  let assert [Styled(_, paint), editor] = children(header)
  assert list.contains(paint, s.bg(0x00AABB))
  let assert glui.Input("#00AABB", _, edit, _) = base(editor)
  assert edit("#ff0000") == red
  assert edit("#nothex") == value
  let assert [first, second] = children(palette)
  assert attr(first, "selected") == "true"
  let assert Handle(_, "click", _, choose) = second
  assert choose("").0 == red
  let draft = fn(text) {
    let assert [header] =
      children(color_picker.color_picker_text(
        "c",
        "Ink",
        text,
        value,
        [],
        False,
        identity,
        color.to_string,
        color_picker.styles(),
      ))
    children(header)
  }
  let assert [preview, editor] = draft("#12")
  assert attr(preview, "label") == "#00AABB"
  assert attr(editor, "invalid") == "true"
  let assert glui.Input("#12", _, type_hex, _) = base(editor)
  assert type_hex("#123") == "#123"
  let assert [Styled(_, paint), editor] = draft("#ff0000")
  assert list.contains(paint, s.bg(0xFF0000))
  assert attr(editor, "invalid") == "false"
}
