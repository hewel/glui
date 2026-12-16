import gleam/int
import gleam/string

/// An opaque RGB color with eight bits per channel.
pub opaque type Color {
  Color(rgb: Int)
}

/// Convert a packed 24-bit RGB value into a color.
pub fn new(rgb: Int) -> Result(Color, Nil) {
  case rgb >= 0 && rgb <= 0xffffff {
    True -> Ok(Color(rgb))
    False -> Error(Nil)
  }
}

/// Build a color from channels, clamping each to 0–255.
pub fn from_rgb(red: Int, green: Int, blue: Int) -> Color {
  Color(
    int.clamp(red, 0, 255)
    * 65_536
    + int.clamp(green, 0, 255)
    * 256
    + int.clamp(blue, 0, 255),
  )
}

/// Return the packed 24-bit RGB value.
pub fn rgb(color: Color) -> Int {
  color.rgb
}

/// Print a color as uppercase `#RRGGBB`.
pub fn to_string(color: Color) -> String {
  let assert Ok(hex) = int.to_base_string(color.rgb, 16)
  "#" <> string.repeat("0", 6 - string.length(hex)) <> string.uppercase(hex)
}

/// Parse `#RRGGBB`, accepting either case but no extra characters.
pub fn parse(value: String) -> Result(Color, Nil) {
  case value {
    "#" <> hex ->
      case int.base_parse(hex, 16) {
        Ok(rgb) ->
          case new(rgb) {
            Ok(color) ->
              case to_string(color) == string.uppercase(value) {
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
