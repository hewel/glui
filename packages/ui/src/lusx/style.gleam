pub type Style {
  Padding(Int)
  Gap(Int)
  Width(Int)
  Height(Int)
  Radius(Int)
  TextSize(Int)
  TextColor(Int)
  Background(Int)
  Hover(List(Style))
  Start
}

pub fn p(units: Int) -> Style {
  Padding(units * 4)
}

pub fn gap(units: Int) -> Style {
  Gap(units * 4)
}

pub fn w(units: Int) -> Style {
  Width(units * 4)
}

pub fn h(units: Int) -> Style {
  Height(units * 4)
}

pub fn rounded_px(px: Int) -> Style {
  Radius(px)
}

pub fn text_px(px: Int) -> Style {
  TextSize(px)
}

pub fn text_color(rgb: Int) -> Style {
  TextColor(rgb)
}

pub fn bg(rgb: Int) -> Style {
  Background(rgb)
}

pub fn hover(styles: List(Style)) -> Style {
  Hover(styles)
}

pub fn start() -> Style {
  Start
}
