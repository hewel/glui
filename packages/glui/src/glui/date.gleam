import gleam/int
import gleam/string

/// A valid Gregorian calendar day (years 0001–9999).
pub opaque type Date {
  Date(year: Int, month: Int, day: Int)
}

/// Build a date without rolling invalid values into another month.
pub fn new(year: Int, month: Int, day: Int) -> Result(Date, Nil) {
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
pub fn to_string(date: Date) -> String {
  month_text(date) <> "-" <> digits(date.day, 2)
}

/// Parse `YYYY-MM-DD` strictly, including leap days.
pub fn parse(value: String) -> Result(Date, Nil) {
  case string.split(value, "-") {
    [year, month, day] ->
      case int.parse(year), int.parse(month), int.parse(day) {
        Ok(year), Ok(month), Ok(day) ->
          case new(year, month, day) {
            Ok(day) ->
              case to_string(day) == value {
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

/// Day of the month, starting at one.
pub fn day(date: Date) -> Int {
  date.day
}

/// Number of days in the given date's month.
pub fn days_in_month(date: Date) -> Int {
  month_days(date.year, date.month)
}

/// Select a day in the same month, rejecting out-of-range values.
pub fn with_day(date: Date, day: Int) -> Result(Date, Nil) {
  new(date.year, date.month, day)
}

/// Print the year and month as `YYYY-MM`.
pub fn month_text(date: Date) -> String {
  digits(date.year, 4) <> "-" <> digits(date.month, 2)
}

fn digits(value: Int, width: Int) -> String {
  let text = int.to_string(value)
  string.repeat("0", width - string.length(text)) <> text
}

/// Move by months, clamping to the calendar range and the last valid day.
pub fn shift_month(date: Date, delta: Int) -> Date {
  let index = { date.year - 1 } * 12 + date.month - 1
  let index = int.clamp(index + delta, 0, 9999 * 12 - 1)
  let year = index / 12 + 1
  let month = index % 12 + 1
  Date(year, month, int.min(date.day, month_days(year, month)))
}

/// Move by days without crossing the limits of the calendar.
pub fn shift_day(date: Date, delta: Int) -> Date {
  let target = date.day + delta
  let last = days_in_month(date)
  case target {
    day if day < 1 -> {
      let previous = shift_month(Date(..date, day: 1), -1)
      case previous.month == date.month {
        True -> previous
        False -> shift_day(Date(..previous, day: days_in_month(previous)), day)
      }
    }
    day if day > last -> {
      let next = shift_month(Date(..date, day: 1), 1)
      case next.month == date.month {
        True -> Date(..date, day: last)
        False -> shift_day(next, day - last - 1)
      }
    }
    day -> Date(..date, day: day)
  }
}

/// Monday is zero and Sunday is six.
pub fn weekday(date: Date) -> Int {
  let year = date.year - 1
  let before_year = year * 365 + year / 4 - year / 100 + year / 400
  let before_month =
    int.range(from: 1, to: date.month, with: 0, run: fn(days, month) {
      days + month_days(date.year, month)
    })
  // Gregorian 0001-01-01 is Monday.
  { before_year + before_month + date.day - 1 } % 7
}
