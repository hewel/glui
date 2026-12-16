import gleam/int
import gleam/list
import gleam/option.{type Option, Some}
import gleam/result
import gleam/string

pub opaque type Style {
  Style(group: String, point: String, width: Int, symbols: String)
}

pub fn style(
  language: String,
  region: Option(String),
  system: Option(String),
) -> Style {
  let symbols = case system {
    Some("latn") -> ""
    Some("arab") -> "٠١٢٣٤٥٦٧٨٩"
    Some("arabext") -> "۰۱۲۳۴۵۶۷۸۹"
    _ ->
      case language, region {
        "ar", Some("DZ")
        | "ar", Some("MA")
        | "ar", Some("TN")
        | "ar", Some("LY")
        -> ""
        "ar", _ -> "٠١٢٣٤٥٦٧٨٩"
        "fa", _ -> "۰۱۲۳۴۵۶۷۸۹"
        _, _ -> ""
      }
  }
  let width = case language, region {
    "hi", _ | "en", Some("IN") -> 2
    _, _ -> 3
  }
  let #(group, point) = case language {
    "ar" | "fa" if symbols != "" -> #("٬", "٫")
    "fr" -> #("\u{202F}", ",")
    "ru" | "uk" | "be" | "pl" | "cs" | "sk" | "fi" | "sv" -> #("\u{00A0}", ",")
    "de" | "es" | "it" | "pt" | "nl" | "id" | "tr" | "vi" -> #(".", ",")
    _ -> #(",", ".")
  }
  Style(group, point, width, symbols)
}

pub fn digits(value: String) -> Bool {
  value != ""
  && list.all(string.to_graphemes(value), fn(c) {
    string.contains("0123456789", c)
  })
}

fn unsigned(value) {
  case value {
    "-" <> rest -> #("-", rest)
    _ -> #("", value)
  }
}

pub fn decimal(value: String) -> Result(#(String, String), Nil) {
  let #(integer, fraction) =
    string.split_once(value, ".") |> result.unwrap(#(value, ""))
  case digits(unsigned(integer).1) && { digits(fraction) || integer == value } {
    True -> Ok(#(integer, fraction))
    False -> Error(Nil)
  }
}

pub fn format(style: Style, integer: String, fraction: String) -> String {
  let #(sign, whole) = unsigned(integer)
  let tail = case fraction, style.symbols {
    "", _ -> []
    _, "" -> [style.point, fraction]
    _, symbols -> [
      style.point,
      ..list.map(string.to_graphemes(fraction), digit(_, symbols))
    ]
  }
  let reversed = list.reverse(string.to_graphemes(whole))
  string.concat([sign, ..group(reversed, 3, style, tail)])
}

fn group(digits, remaining, style: Style, acc) {
  case digits, remaining {
    [], _ -> acc
    _, 0 -> group(digits, style.width, style, [style.group, ..acc])
    [d, ..rest], _ ->
      group(rest, remaining - 1, style, [digit(d, style.symbols), ..acc])
  }
}

fn digit(d, symbols) {
  case symbols {
    "" -> d
    _ -> string.slice(symbols, result.unwrap(int.parse(d), 0), 1)
  }
}
