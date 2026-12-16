//// Calendar, clock, and RGB editors for controlled forms.

import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import glui
import glui/color.{type Color}
import glui/components as c
import glui/date.{type Date}
import glui/forms
import glui/style as s
import glui/time.{type Clock, type Time, Clock}

/// Localize the calendar chrome; `weekdays` runs from Monday through Sunday.
pub type CalendarLabels {
  CalendarLabels(
    title: String,
    previous: String,
    next: String,
    weekdays: List(String),
  )
}

/// ID of a day control, for initial focus and keyboard movement across months.
pub fn day_id(id: String, date: Date) -> String {
  id <> "-" <> date.to_string(date)
}

/// Render a month around `cursor`, with an independent selected value. On a
/// keyboard move, `navigate(date, True)` should focus `day_id(id, date)` after
/// the next render. A pointer month change should leave focus on its button.
pub fn date_picker(
  id: String,
  labels: CalendarLabels,
  cursor: Date,
  value: Option(Date),
  navigate: fn(Date, Bool) -> msg,
  select: fn(Date) -> msg,
  ignore: msg,
) -> glui.Node(msg) {
  let previous = date.shift_month(cursor, -1)
  let next = date.shift_month(cursor, 1)
  let days =
    int.range(
      from: date.days_in_month(cursor),
      to: 0,
      with: [],
      run: fn(nodes, day) {
        let assert Ok(day) = date.with_day(cursor, day)
        [
          calendar_day(id, day, cursor, value, navigate, select, ignore),
          ..nodes
        ]
      },
    )
  let assert Ok(first) = date.with_day(cursor, 1)
  let leading = list.repeat(c.box([]), date.weekday(first))
  let weekday_headers =
    list.map(labels.weekdays |> list.take(7), fn(name) {
      c.label(name)
      |> glui.role("columnheader")
      |> glui.style([s.align_center(), s.text_token("muted")])
    })
  c.column([
    c.row([
      c.compact_button(
        id <> "-previous",
        labels.previous,
        c.Secondary,
        previous == cursor,
        navigate(previous, False),
      ),
      c.label(date.month_text(cursor))
        |> glui.style([s.grow(), s.align_center()]),
      c.compact_button(
        id <> "-next",
        labels.next,
        c.Secondary,
        next == cursor,
        navigate(next, False),
      ),
    ])
      |> glui.style([s.gap(1)]),
    c.grid(7, list.append(weekday_headers, list.append(leading, days)))
      |> glui.role("grid")
      |> glui.label(labels.title <> " " <> date.month_text(cursor))
      |> glui.style([s.gap(1)]),
  ])
  |> glui.style([s.gap(2)])
}

fn calendar_day(
  id: String,
  day: Date,
  cursor: Date,
  value: Option(Date),
  navigate: fn(Date, Bool) -> msg,
  select: fn(Date) -> msg,
  ignore: msg,
) -> glui.Node(msg) {
  c.compact_button(
    day_id(id, day),
    int.to_string(date.day(day)),
    c.Quiet,
    False,
    select(day),
  )
  |> glui.label(date.to_string(day))
  |> glui.tab_index(case day == cursor {
    True -> 0
    False -> -1
  })
  |> glui.selected(value == Some(day))
  |> glui.style([
    s.px(0),
    s.min_w(0),
    s.tabular_nums(),
    s.selected([
      s.bg_token("selected_surface"),
      s.text_token("selected_ink"),
      s.weight(600),
    ]),
  ])
  |> glui.listen("key_down", False, fn(key) {
    let next = case key {
      "ArrowLeft" -> Some(date.shift_day(day, -1))
      "ArrowRight" -> Some(date.shift_day(day, 1))
      "ArrowUp" -> Some(date.shift_day(day, -7))
      "ArrowDown" -> Some(date.shift_day(day, 7))
      "Home" -> Some(date.shift_day(day, -date.weekday(day)))
      "End" -> Some(date.shift_day(day, 6 - date.weekday(day)))
      "PageUp" -> Some(date.shift_month(day, -1))
      "PageDown" -> Some(date.shift_month(day, 1))
      _ -> None
    }
    case next {
      Some(next) -> #(navigate(next, True), True)
      None -> #(ignore, False)
    }
  })
}

/// Localized time editor labels and recoverable range errors.
pub type ClockLabels {
  ClockLabels(
    hour: String,
    minute: String,
    hour_error: String,
    minute_error: String,
  )
}

/// Edit a 24-hour time with numeric fields and optional presets. IDs use the
/// `-hour`, `-minute`, and `-preset-<choice-id>` suffixes.
pub fn time_picker(
  id: String,
  labels: ClockLabels,
  draft: Clock,
  presets: List(c.Choice(Time)),
  change: fn(Clock) -> msg,
  submit: msg,
) -> glui.Node(msg) {
  let hour =
    forms.field(
      labels.hour,
      "",
      c.number_input(
        id <> "-hour",
        labels.hour,
        draft.hour,
        placeholder: "00",
        disabled: False,
        invalid: False,
        change: fn(hour) { change(Clock(..draft, hour: hour)) },
        submit: submit,
      ),
      range_error(draft.hour, 23, labels.hour_error),
    )
  let minute =
    forms.field(
      labels.minute,
      "",
      c.number_input(
        id <> "-minute",
        labels.minute,
        draft.minute,
        placeholder: "00",
        disabled: False,
        invalid: False,
        change: fn(minute) { change(Clock(..draft, minute: minute)) },
        submit: submit,
      ),
      range_error(draft.minute, 59, labels.minute_error),
    )
  let selected = time.parse_clock(draft)
  let presets =
    list.map(presets, fn(item) {
      c.compact_button(
        id <> "-preset-" <> item.id,
        item.label,
        c.Secondary,
        item.disabled,
        change(time.clock(item.value)),
      )
      |> glui.selected(selected == Ok(item.value))
      |> glui.style([
        s.selected([
          s.bg_token("selected_surface"),
          s.text_token("selected_ink"),
        ]),
      ])
    })
  c.column([
    c.grid(2, [hour, minute]),
    c.row(presets) |> glui.style([s.wrap(), s.gap(2)]),
  ])
}

fn range_error(value: String, max: Int, message: String) -> Option(String) {
  case int.parse(value) {
    Ok(number) if number >= 0 && number <= max -> None
    _ -> Some(message)
  }
}

/// Edit an exact RGB value with a live preview and named swatches. An invalid
/// value never changes the preview to an arbitrary fallback color.
pub fn color_picker(
  id: String,
  title: String,
  invalid: String,
  value: String,
  swatches: List(c.Choice(Color)),
  change: fn(String) -> msg,
  submit: msg,
) -> glui.Node(msg) {
  let parsed = color.parse(value)
  let hint = case parsed {
    Ok(_) -> None
    Error(_) -> Some(invalid)
  }
  let editor =
    forms.field(
      title,
      "",
      c.input(
        id,
        title,
        value,
        placeholder: "#RRGGBB",
        disabled: False,
        invalid: False,
        change: change,
        submit: submit,
      ),
      hint,
    )
  let strip = case parsed {
    Ok(color) -> [
      c.box([])
      |> glui.role("img")
      |> glui.label(color.to_string(color))
      |> glui.style([s.bg(color.rgb(color)), s.h(5), s.rounded_px(5)]),
    ]
    Error(_) -> []
  }
  let actions =
    list.map(swatches, fn(item) {
      c.compact_button(
        id <> "-" <> item.id,
        item.label,
        c.Secondary,
        item.disabled,
        change(color.to_string(item.value)),
      )
      |> glui.label(item.label <> " " <> color.to_string(item.value))
      |> glui.selected(parsed == Ok(item.value))
      |> glui.style([
        s.selected([
          s.bg_token("selected_surface"),
          s.text_token("selected_ink"),
        ]),
      ])
    })
  c.column([
    editor,
    ..list.append(strip, [c.row(actions) |> glui.style([s.wrap(), s.gap(2)])])
  ])
}
