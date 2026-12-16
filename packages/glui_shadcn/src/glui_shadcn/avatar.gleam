import gleam/option.{type Option, None, Some}
import glui.{type Node}
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Styles {
  Styles(root: List(Style), image: List(Style), fallback: List(Style))
}

pub fn styles() -> Styles {
  Styles([], [], [])
}

pub fn avatar(
  image_src: Option(String),
  fallback: String,
  alt: String,
  size: t.Size,
) -> Node(msg) {
  avatar_with(image_src, fallback, alt, size, styles())
}

pub fn avatar_with(
  image_src: Option(String),
  fallback: String,
  alt: String,
  size: t.Size,
  styles: Styles,
) -> Node(msg) {
  let side = t.control_height(size)
  let content = case image_src {
    Some(src) if src != "" ->
      glui.column([])
      |> glui.attr("image", src)
      |> glui.style([
        s.w_percent(100),
        s.h_percent(100),
        t.rounded(t.RadiusFull),
        ..styles.image
      ])
    None | Some(_) ->
      glui.text(fallback)
      |> glui.style([
        t.text(t.Foreground),
        s.weight(t.weight_value(t.Medium)),
        s.text_px(side / 3 + 1),
        ..styles.fallback
      ])
  }
  glui.row([glui.attr(content, "a11y_hidden", "true")])
  |> glui.role("img")
  |> glui.label(alt)
  |> glui.style(control.compose(
    [
      s.center(),
      s.items_center(),
      s.clip(),
      t.rounded(t.RadiusFull),
      t.bg(t.Muted),
    ],
    [],
    [s.w_px(side), s.h_px(side)],
    [],
    styles.root,
  ))
}
