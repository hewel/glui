import lusx/style.{type Style, Property, Token}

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
