import gleam/int
import glui.{type Node}
import glui/style as s
import glui_shadcn/tokens as t

pub fn text(content: String) -> Node(msg) {
  glui.text(content)
  |> glui.style([
    s.align_left(),
    s.text_wrap(),
    t.text(t.Foreground),
    ..t.typography(t.TextBase, t.Relaxed, t.Regular)
  ])
}

pub fn muted(content: String) -> Node(msg) {
  glui.text(content)
  |> glui.style([
    s.align_left(),
    s.text_wrap(),
    t.text(t.MutedForeground),
    ..t.typography(t.TextSm, t.Normal, t.Regular)
  ])
}

pub fn lead(content: String) -> Node(msg) {
  glui.text(content)
  |> glui.style([
    s.align_left(),
    s.text_wrap(),
    t.text(t.MutedForeground),
    ..t.typography(t.TextXl, t.Snug, t.Regular)
  ])
}

pub fn small(content: String) -> Node(msg) {
  glui.text(content)
  |> glui.style([s.align_left(), ..t.typography(t.TextSm, t.Tight, t.Medium)])
}

pub fn code(content: String) -> Node(msg) {
  glui.rich_text([glui.Span(content, [glui.Code])])
  |> glui.style([
    s.align_left(),
    t.bg(t.Muted),
    t.rounded(t.RadiusXs),
    t.corners(),
    t.padding_x(t.Space1),
    ..t.typography(t.TextSm, t.Normal, t.Semibold)
  ])
}

pub fn heading(level: Int, content: String) -> Node(msg) {
  let level = int.clamp(level, 1, 6)
  let size = case level {
    1 -> t.Text4xl
    2 -> t.Text3xl
    3 -> t.Text2xl
    _ -> t.TextXl
  }
  let weight = case level {
    1 -> t.Bold
    _ -> t.Semibold
  }
  glui.text(content)
  |> glui.role("heading")
  |> glui.attr("a11y_level", int.to_string(level))
  |> glui.label(content)
  |> glui.style([
    s.align_left(),
    s.text_wrap(),
    s.tracking(-25),
    ..t.typography(size, t.Tight, weight)
  ])
}

pub fn blockquote(content: String) -> Node(msg) {
  glui.text(content)
  |> glui.role("blockquote")
  |> glui.style([
    s.align_left(),
    s.text_wrap(),
    s.border_left_token(2, t.color_token(t.Border)),
    s.padding(0, 0, 0, t.space_px(t.Space6)),
    t.text(t.MutedForeground),
    s.italic(),
    ..t.typography(t.TextBase, t.Relaxed, t.Regular)
  ])
}
