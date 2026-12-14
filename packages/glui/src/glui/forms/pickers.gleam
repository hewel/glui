//// Calendar, clock, and RGB editors for controlled forms.

import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import glui/style as s
import glui
import glui/components as c
import glui/forms

/// A valid Gregorian calendar day (years 0001–9999).
pub opaque type Date {
  Date(year: Int, month: Int, day: Int)
}

/// Build a date without rolling invalid values into another month.
pub fn date(year: Int, month: Int, day: Int) -> Result(Date, Nil) {
  case
    year >= 1
    && year <= 9999
    && month >= 1
    && month <= 12
    && day >= 1
    && day <= month_days(year, month)
  {
    True -> Ok(Date(year, month, day))
    False -> Error(Nil)
  }
}

/// Print an ISO calendar date, always `YYYY-MM-DD`.
pub fn date_text(date: Date) -> String {
  month_text(date) <> "-" <> digits(date.day, 2)
}

/// Parse `YYYY-MM-DD` strictly, including leap days.
pub fn parse_date(value: String) -> Result(Date, Nil) {
  case string.split(value, "-") {
    [year, month, day] ->
      case int.parse(year), int.parse(month), int.parse(day) {
        Ok(year), Ok(month), Ok(day) ->
          case date(year, month, day) {
            Ok(day) ->
              case date_text(day) == value {
                True -> Ok(day)
                False -> Error(Nil)
              }
            Error(_) -> Error(Nil)
          }
        _, _, _ -> Error(Nil)
      }
    _ -> Error(Nil)
  }
}

fn month_days(year: Int, month: Int) -> Int {
  case month {
    4 | 6 | 9 | 11 -> 30
    2 ->
      case leap(year) {
        True -> 29
        False -> 28
      }
    _ -> 31
  }
}

fn leap(year: Int) -> Bool {
  year % 4 == 0 && { year % 100 != 0 || year % 400 == 0 }
}

fn month_text(date: Date) -> String {
  digits(date.year, 4) <> "-" <> digits(date.month, 2)
}

fn digits(value: Int, width: Int) -> String {
  pad(int.to_string(value), width)
}

fn pad(value: String, width: Int) -> String {
  string.repeat("0", int.max(0, width - string.length(value))) <> value
}

fn shift_month(date: Date, delta: Int) -> Date {
  let index = { date.year - 1 } * 12 + date.month - 1
  let index = int.clamp(index + delta, 0, 9999 * 12 - 1)
  let year = index / 12 + 1
  let month = index % 12 + 1
  Date(year, month, int.min(date.day, month_days(year, month)))
}

fn shift_day(date: Date, delta: Int) -> Date {
  case delta {
    0 -> date
    _ if delta > 0 -> {
      let next = case date.day < month_days(date.year, date.month) {
        True -> Date(..date, day: date.day + 1)
        False ->
          case date.year, date.month {
            9999, 12 -> date
            _, _ -> shift_month(Date(..date, day: 1), 1)
          }
      }
      shift_day(next, delta - 1)
    }
    _ -> {
      let previous = case date.day > 1 {
        True -> Date(..date, day: date.day - 1)
        False ->
          case date.year, date.month {
            1, 1 -> date
            _, _ -> {
              let previous = shift_month(date, -1)
              Date(..previous, day: month_days(previous.year, previous.month))
            }
          }
      }
      shift_day(previous, delta + 1)
    }
  }
}

fn weekday(date: Date) -> Int {
  let year = date.year - 1
  let before_year = year * 365 + year / 4 - year / 100 + year / 400
  let before_month =
    int.range(from: 1, to: date.month, with: 0, run: fn(days, month) {
      days + month_days(date.year, month)
    })
  // Gregorian 0001-01-01 is Monday.
  { before_year + before_month + date.day - 1 } % 7
}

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
  id <> "-" <> date_text(date)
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
  let previous = shift_month(cursor, -1)
  let next = shift_month(cursor, 1)
  let days =
    int.range(
      from: month_days(cursor.year, cursor.month),
      to: 0,
      with: [],
      run: fn(nodes, day) {
        let day = Date(..cursor, day: day)
        [
          calendar_day(id, day, cursor, value, navigate, select, ignore),
          ..nodes
        ]
      },
    )
  let leading = list.repeat(c.box([]), weekday(Date(..cursor, day: 1)))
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
      c.label(month_text(cursor)) |> glui.style([s.grow(), s.align_center()]),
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
      |> glui.label(labels.title <> " " <> month_text(cursor))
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
    int.to_string(day.day),
    c.Quiet,
    False,
    select(day),
  )
  |> glui.label(date_text(day))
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
      "ArrowLeft" -> Some(shift_day(day, -1))
      "ArrowRight" -> Some(shift_day(day, 1))
      "ArrowUp" -> Some(shift_day(day, -7))
      "ArrowDown" -> Some(shift_day(day, 7))
      "Home" -> Some(shift_day(day, -weekday(day)))
      "End" -> Some(shift_day(day, 6 - weekday(day)))
      "PageUp" -> Some(shift_month(day, -1))
      "PageDown" -> Some(shift_month(day, 1))
      _ -> None
    }
    case next {
      Some(next) -> #(navigate(next, True), True)
      None -> #(ignore, False)
    }
  })
}

/// A valid local hour and minute on a 24-hour clock, with no date or time zone.
pub opaque type Time {
  Time(hour: Int, minute: Int)
}

/// Build a clock time in the valid range 00:00–23:59.
pub fn time(hour: Int, minute: Int) -> Result(Time, Nil) {
  case hour >= 0 && hour <= 23 && minute >= 0 && minute <= 59 {
    True -> Ok(Time(hour, minute))
    False -> Error(Nil)
  }
}

/// Print a local time as `HH:mm`.
pub fn time_text(time: Time) -> String {
  digits(time.hour, 2) <> ":" <> digits(time.minute, 2)
}

/// Parse a canonical `HH:mm` time.
pub fn parse_time(value: String) -> Result(Time, Nil) {
  case string.split(value, ":") {
    [hour, minute] ->
      case parse_clock(Clock(hour, minute)) {
        Ok(time) ->
          case time_text(time) == value {
            True -> Ok(time)
            False -> Error(Nil)
          }
        Error(_) -> Error(Nil)
      }
    _ -> Error(Nil)
  }
}

/// The raw two-field clock draft; incomplete or invalid input stays editable.
pub type Clock {
  Clock(hour: String, minute: String)
}

/// Start editing a valid time.
pub fn clock(value: Time) -> Clock {
  Clock(digits(value.hour, 2), digits(value.minute, 2))
}

/// Validate both clock fields without normalizing incomplete values in place.
pub fn parse_clock(clock: Clock) -> Result(Time, Nil) {
  case int.parse(clock.hour), int.parse(clock.minute) {
    Ok(hour), Ok(minute) -> time(hour, minute)
    _, _ -> Error(Nil)
  }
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
  let selected = parse_clock(draft)
  let presets =
    list.map(presets, fn(item) {
      c.compact_button(
        id <> "-preset-" <> item.id,
        item.label,
        c.Secondary,
        item.disabled,
        change(clock(item.value)),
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

/// An opaque RGB color with eight bits per channel.
pub opaque type Color {
  Color(rgb: Int)
}

/// Convert a packed 24-bit RGB value into a color.
pub fn color(rgb: Int) -> Result(Color, Nil) {
  case rgb >= 0 && rgb <= 0xffffff {
    True -> Ok(Color(rgb))
    False -> Error(Nil)
  }
}

/// Return a packed 24-bit value for Glui styles.
pub fn rgb(color: Color) -> Int {
  color.rgb
}

/// Print a color as uppercase `#RRGGBB`.
pub fn color_text(color: Color) -> String {
  let assert Ok(hex) = int.to_base_string(color.rgb, 16)
  "#" <> pad(string.uppercase(hex), 6)
}

/// Parse `#RRGGBB`, accepting either case but no extra characters.
pub fn parse_color(value: String) -> Result(Color, Nil) {
  case value {
    "#" <> hex ->
      case int.base_parse(hex, 16) {
        Ok(rgb) ->
          case color(rgb) {
            Ok(color) ->
              case color_text(color) == string.uppercase(value) {
                True -> Ok(color)
                False -> Error(Nil)
              }
            Error(_) -> Error(Nil)
          }
        Error(_) -> Error(Nil)
      }
    _ -> Error(Nil)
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
  let parsed = parse_color(value)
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
      |> glui.label(color_text(color))
      |> glui.style([s.bg(rgb(color)), s.h(5), s.rounded_px(5)]),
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
        change(color_text(item.value)),
      )
      |> glui.label(item.label <> " " <> color_text(item.value))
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
