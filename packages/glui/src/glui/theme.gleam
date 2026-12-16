import gleam/int
import gleam/option.{type Option, None, Some}
import gleam/string
import glui
import glui/style.{type Style, Property, Token, TokenRgba}
import glui/subscription

/// Override inherited contrast. Leave this unset to follow the host setting.
pub fn high_contrast(node: glui.Node(msg), enabled: Bool) -> glui.Node(msg) {
  glui.attr(node, "contrast", case enabled {
    True -> "high"
    False -> "normal"
  })
}

/// Receive the host high-contrast preference (`GLUI_HIGH_CONTRAST` on
/// hosts without a system preference), independently of the app override.
pub fn system_contrast(then: fn(Bool) -> msg) -> subscription.Subscription(msg) {
  subscription.platform("contrast", fn(value) { then(value == "high") })
}

/// Receive the platform's optional accent as an sRGB 0xRRGGBB integer, or
/// None when unavailable. Apps choose whether to apply it.
pub fn system_accent(
  then: fn(Option(Int)) -> msg,
) -> subscription.Subscription(msg) {
  subscription.platform("accent", fn(value) { then(parse_accent(value)) })
}

fn parse_accent(value: String) -> Option(Int) {
  case value {
    "#+" <> _ | "#-" <> _ -> None
    "#" <> hex ->
      case string.code_unit_size(hex) == 6 {
        False -> None
        True ->
          case int.base_parse(hex, 16) {
            Ok(rgb) -> Some(rgb)
            Error(_) -> None
          }
      }
    _ -> None
  }
}

pub fn system() -> Style {
  Property("theme", 0, 0, 0, 0)
}

pub fn light() -> Style {
  Property("theme", 1, 0, 0, 0)
}

pub fn dark() -> Style {
  Property("theme", 2, 0, 0, 0)
}

pub fn token(name: String, rgb: Int) -> Style {
  Token(name, rgb)
}

pub fn token_rgba(name: String, r: Int, g: Int, b: Int, a: Int) -> Style {
  TokenRgba(name, style.rgba(r, g, b, a))
}
