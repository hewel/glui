import lusx/style.{type Style, Property, Token, TokenRgba}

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
