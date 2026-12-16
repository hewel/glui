import gleam/list
import glui.{type Node}
import glui/headless/tooltip as h_tooltip
import glui/style.{type Style} as s
import glui_shadcn/tokens as t

pub type Styles {
  Styles(content: List(Style), text: List(Style))
}

pub fn styles() -> Styles {
  Styles([], [])
}

pub fn text(
  parts: h_tooltip.Parts(msg),
  trigger: Node(msg),
  label: String,
) -> Node(msg) {
  attach(parts, trigger, glui.text(label))
}

pub fn attach(
  parts: h_tooltip.Parts(msg),
  trigger: Node(msg),
  content: Node(msg),
) -> Node(msg) {
  attach_with(parts, trigger, content, styles())
}

pub fn attach_with(
  parts: h_tooltip.Parts(msg),
  trigger: Node(msg),
  content: Node(msg),
  styles: Styles,
) -> Node(msg) {
  let opener = h_tooltip.trigger(parts)(trigger)
  case h_tooltip.parts_mounted(parts) {
    False -> glui.column([opener])
    True -> {
      let ink = [
        s.align_left(),
        s.text_wrap(),
        t.text(t.Background),
        ..t.typography(t.TextXs, t.Normal, t.Medium)
      ]
      let bubble = [
        s.max_w(80),
        t.bg(t.Foreground),
        t.text(t.Background),
        t.padding_x(t.Space3),
        t.padding_y(t.Space1),
        t.rounded(t.RadiusSm),
        t.corners(),
        ..t.elevation(t.ElevationSm)
      ]
      let surface =
        glui.column([glui.style(content, list.append(ink, styles.text))])
        |> glui.style(list.append(bubble, styles.content))
      glui.column([opener, h_tooltip.content(parts)(surface)])
    }
  }
  |> glui.style([s.items_start(), s.start()])
}
