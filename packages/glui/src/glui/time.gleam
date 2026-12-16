import gleam/int
import gleam/string

/// A valid local hour and minute on a 24-hour clock, with no date or time zone.
pub opaque type Time {
  Time(hour: Int, minute: Int)
}

/// Build a clock time in the valid range 00:00–23:59.
pub fn new(hour: Int, minute: Int) -> Result(Time, Nil) {
  case hour >= 0 && hour <= 23 && minute >= 0 && minute <= 59 {
    True -> Ok(Time(hour, minute))
    False -> Error(Nil)
  }
}

/// Print a local time as `HH:mm`.
pub fn to_string(time: Time) -> String {
  let draft = clock(time)
  draft.hour <> ":" <> draft.minute
}

/// Parse a canonical `HH:mm` time.
pub fn parse(value: String) -> Result(Time, Nil) {
  case string.split(value, ":") {
    [hour, minute] ->
      case parse_clock(Clock(hour, minute)) {
        Ok(time) ->
          case to_string(time) == value {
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
  Clock(digits(value.hour), digits(value.minute))
}

fn digits(value: Int) -> String {
  case value < 10 {
    True -> "0" <> int.to_string(value)
    False -> int.to_string(value)
  }
}

/// Move by minutes, wrapping across midnight in either direction.
pub fn shift_minutes(time: Time, delta: Int) -> Time {
  let minutes = { time.hour * 60 + time.minute + delta % 1440 + 1440 } % 1440
  Time(minutes / 60, minutes % 60)
}

/// Validate both clock fields without normalizing incomplete values in place.
pub fn parse_clock(clock: Clock) -> Result(Time, Nil) {
  case int.parse(clock.hour), int.parse(clock.minute) {
    Ok(hour), Ok(minute) -> new(hour, minute)
    _, _ -> Error(Nil)
  }
}
