import glui.{type Node}
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    root: List(Style),
    header: List(Style),
    title: List(Style),
    description: List(Style),
    content: List(Style),
    footer: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles(
    root: [],
    header: [],
    title: [],
    description: [],
    content: [],
    footer: [],
  )
}

pub fn card(children: List(Node(msg))) -> Node(msg) {
  card_with(children, styles())
}

pub fn card_with(children: List(Node(msg)), styles: Styles) -> Node(msg) {
  let base = [
    s.stretch(),
    s.start(),
    s.w_percent(100),
    t.padding(t.Space6),
    t.gap(t.Space6),
    t.rounded(t.RadiusLg),
    t.corners(),
    t.border(t.Border),
    t.bg(t.Card),
    t.text(t.CardForeground),
    s.shadow_sm(),
  ]
  glui.column(children)
  |> glui.style(control.compose(base, [], [], [], styles.root))
}

pub fn header(children: List(Node(msg))) -> Node(msg) {
  header_with(children, styles())
}

pub fn header_with(children: List(Node(msg)), styles: Styles) -> Node(msg) {
  glui.column(children)
  |> glui.style(control.compose(
    [s.stretch(), s.start(), t.gap(t.Space2)],
    [],
    [],
    [],
    styles.header,
  ))
}

pub fn title(text: String) -> Node(msg) {
  title_with(text, styles())
}

pub fn title_with(text: String, styles: Styles) -> Node(msg) {
  glui.text(text)
  |> glui.style(control.compose(
    [
      s.align_left(),
      s.text_wrap(),
      ..t.typography(t.TextBase, t.Tight, t.Semibold)
    ],
    [],
    [],
    [],
    styles.title,
  ))
}

pub fn description(text: String) -> Node(msg) {
  description_with(text, styles())
}

pub fn description_with(text: String, styles: Styles) -> Node(msg) {
  let base = [
    s.align_left(),
    s.text_wrap(),
    t.text(t.MutedForeground),
    ..t.typography(t.TextSm, t.Normal, t.Regular)
  ]
  glui.text(text)
  |> glui.style(control.compose(base, [], [], [], styles.description))
}

pub fn content(children: List(Node(msg))) -> Node(msg) {
  content_with(children, styles())
}

pub fn content_with(children: List(Node(msg)), styles: Styles) -> Node(msg) {
  glui.column(children)
  |> glui.style(control.compose(
    [s.stretch(), s.start()],
    [],
    [],
    [],
    styles.content,
  ))
}

pub fn footer(children: List(Node(msg))) -> Node(msg) {
  footer_with(children, styles())
}

pub fn footer_with(children: List(Node(msg)), styles: Styles) -> Node(msg) {
  glui.row(children)
  |> glui.style(control.compose(
    [s.items_center(), s.start(), t.gap(t.Space2)],
    [],
    [],
    [],
    styles.footer,
  ))
}
