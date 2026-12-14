import gleam/int
import gleam/list
import gleam/string
import glui/subscription
import glui

/// A locale tag; use `locale` to construct one from user or host preferences.
pub opaque type Locale {
  Locale(tag: String, language: String, script: String)
}

/// Logical reading and layout direction.
pub type Direction {
  LeftToRight
  RightToLeft
}

/// A cardinal plural category. Always provide an `other` message as fallback.
pub type Plural {
  Zero
  One
  Two
  Few
  Many
  Other
}

/// Normalize a BCP 47 or POSIX locale tag. Language is lowercase; language
/// matching ignores region. Empty tags, `C`, and `POSIX` fall back to `en`.
pub fn locale(value: String) -> Locale {
  let value =
    value
    |> string.trim()
    |> before(".")
    |> before("@")
    |> before(":")
    |> string.split("_")
    |> string.join("-")
    |> string.lowercase()
  case string.split(value, "-") {
    ["", ..] | ["c", ..] | ["posix", ..] | ["und", ..] | [] ->
      Locale("en", "en", "")
    [language, second, ..] ->
      case string.length(second) {
        4 -> Locale(value, language, second)
        _ -> Locale(value, language, "")
      }
    [language, ..] -> Locale(value, language, "")
  }
}

fn before(value: String, delimiter: String) -> String {
  case string.split_once(value, delimiter) {
    Ok(#(left, _)) -> left
    Error(_) -> value
  }
}

/// The normalized, case-insensitive language tag, including region if present.
pub fn tag(value: Locale) -> String {
  value.tag
}

/// The primary language subtag, for selecting a translation catalog.
pub fn language(value: Locale) -> String {
  value.language
}

/// Infer reading direction from an explicit script or the primary language.
pub fn direction(value: Locale) -> Direction {
  case value.script {
    "arab" | "hebr" | "thaa" | "nkoo" | "adlm" | "syrc" -> RightToLeft
    "" ->
      case value.language {
        "ar"
        | "fa"
        | "he"
        | "iw"
        | "ur"
        | "ps"
        | "dv"
        | "yi"
        | "ckb"
        | "sd"
        | "ug" -> RightToLeft
        _ -> LeftToRight
      }
    _ -> LeftToRight
  }
}

/// Inherit locale and its reading direction on this UI subtree. Apply to the
/// root for a locale switch; nested nodes may opt into a different language.
pub fn apply(node: glui.Node(msg), value: Locale) -> glui.Node(msg) {
  node |> glui.attr("locale", tag(value)) |> with_direction(direction(value))
}

/// Override the reading direction of a subtree independently of its language.
pub fn with_direction(node: glui.Node(msg), value: Direction) -> glui.Node(msg) {
  glui.attr(node, "direction", case value {
    LeftToRight -> "ltr"
    RightToLeft -> "rtl"
  })
}

/// Override inherited contrast. Leave this unset to follow the host setting.
pub fn high_contrast(node: glui.Node(msg), enabled: Bool) -> glui.Node(msg) {
  glui.attr(node, "contrast", case enabled {
    True -> "high"
    False -> "normal"
  })
}

/// Receive the host locale at app startup, including `GLUI_LOCALE` overrides.
pub fn system_locale(
  then: fn(Locale) -> msg,
) -> subscription.Subscription(msg) {
  subscription.platform("locale", fn(value) { then(locale(value)) })
}

/// Receive the host high-contrast preference (`GLUI_HIGH_CONTRAST` on
/// hosts without a system preference), independently of the app override.
pub fn system_contrast(
  then: fn(Bool) -> msg,
) -> subscription.Subscription(msg) {
  subscription.platform("contrast", fn(value) { then(value == "high") })
}

/// Integer cardinal rules for Arabic, Chinese, English, French, German,
/// Hindi, Indonesian, Japanese, Korean, Persian, Russian, Turkish, Ukrainian,
/// Vietnamese and the related East Slavic Belarusian rules. Unrecognized
/// locales fall back to the English one/other rule. Signs are ignored.
pub fn plural(value: Locale, count: Int) -> Plural {
  // Reduce before taking an absolute value, including for the smallest Int.
  let last = int.absolute_value(count % 10)
  let hundreds = int.absolute_value(count % 100)
  let one = count == 1 || count == -1
  case value.language {
    "zh" | "id" | "ja" | "ko" | "vi" -> Other
    "ar" ->
      case count {
        0 -> Zero
        1 | -1 -> One
        2 | -2 -> Two
        _ if hundreds >= 3 && hundreds <= 10 -> Few
        _ if hundreds >= 11 -> Many
        _ -> Other
      }
    "ru" | "uk" | "be" ->
      case last {
        1 if hundreds != 11 -> One
        2 | 3 | 4 if hundreds < 12 || hundreds > 14 -> Few
        _ -> Many
      }
    "fr" if count != 0 && count % 1_000_000 == 0 -> Many
    "fr" | "fa" | "hi" if count == 0 || one -> One
    _ if one -> One
    _ -> Other
  }
}

/// Substitute `{name}` variables. Missing variables remain visible; substituted
/// text is not interpreted as another placeholder. Use simple names without braces.
pub fn format(pattern: String, values: List(#(String, String))) -> String {
  case string.split(pattern, "{") {
    [] -> pattern
    [head, ..parts] ->
      [head, ..list.map(parts, fn(part) { substitute(part, values) })]
      |> string.concat()
  }
}

fn substitute(part: String, values: List(#(String, String))) -> String {
  case string.split_once(part, "}") {
    Ok(#(name, tail)) ->
      case list.key_find(values, name) {
        Ok(value) -> value <> tail
        Error(_) -> "{" <> part
      }
    Error(_) -> "{" <> part
  }
}

/// Render a cardinal message, supplying the formatted `{count}` variable.
/// Missing categories use the provided `other` message.
pub fn plural_text(
  value: Locale,
  count: Int,
  forms: List(#(Plural, String)),
  other: String,
) -> String {
  let pattern = case list.key_find(forms, plural(value, count)) {
    Ok(pattern) -> pattern
    Error(_) -> other
  }
  format(pattern, [#("count", format_int(value, count))])
}

/// Format an integer with locale grouping and digits. Arabic and Persian use
/// their customary digits; Hindi groups as 12,34,567. Other locales use
/// their documented language family separator or comma as a fallback.
pub fn format_int(value: Locale, number: Int) -> String {
  let #(sign, digits) = case int.to_string(number) {
    "-" <> digits -> #("-", digits)
    digits -> #("", digits)
  }
  let separator = case value.language {
    "ar" | "fa" -> "٬"
    "fr" -> " "
    "ru" | "uk" | "be" -> " "
    "de" | "id" | "tr" | "vi" -> "."
    _ -> ","
  }
  let following = case value.language {
    "hi" -> 2
    _ -> 3
  }
  let symbols = case value.language {
    "ar" -> ["٠", "١", "٢", "٣", "٤", "٥", "٦", "٧", "٨", "٩"]
    "fa" -> ["۰", "۱", "۲", "۳", "۴", "۵", "۶", "۷", "۸", "۹"]
    _ -> []
  }
  let digits = string.to_graphemes(digits) |> list.reverse()
  let rendered = group(digits, 3, following, separator, symbols, [])
  string.concat([sign, ..rendered])
}

fn group(
  digits: List(String),
  remaining: Int,
  following: Int,
  separator: String,
  symbols: List(String),
  acc: List(String),
) -> List(String) {
  case digits, remaining {
    [], _ -> acc
    _, 0 ->
      group(digits, following, following, separator, symbols, [separator, ..acc])
    [digit, ..rest], _ ->
      group(rest, remaining - 1, following, separator, symbols, [
        local_digit(digit, symbols),
        ..acc
      ])
  }
}

fn local_digit(digit: String, symbols: List(String)) -> String {
  case symbols, int.parse(digit) {
    [], _ | _, Error(_) -> digit
    _, Ok(index) -> index_symbol(symbols, index, digit)
  }
}

fn index_symbol(symbols: List(String), index: Int, fallback: String) -> String {
  case symbols, index {
    [symbol, ..], 0 -> symbol
    [_, ..rest], _ -> index_symbol(rest, index - 1, fallback)
    [], _ -> fallback
  }
}
