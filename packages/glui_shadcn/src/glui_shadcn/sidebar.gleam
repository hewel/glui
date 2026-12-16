import gleam/option.{type Option, None, Some}
import glui.{type Node}
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    root: List(Style),
    header: List(Style),
    content: List(Style),
    footer: List(Style),
    group: List(Style),
    group_label: List(Style),
    item: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [], [], [])
}

pub fn sidebar(
  id: String,
  label: String,
  header: List(Node(msg)),
  content: List(Node(msg)),
  footer: List(Node(msg)),
) -> Node(msg) {
  sidebar_with(id, label, header, content, footer, styles())
}

pub fn sidebar_with(
  id: String,
  label: String,
  header: List(Node(msg)),
  content: List(Node(msg)),
  footer: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let body =
    glui.column(content)
    |> glui.style([
      s.stretch(),
      s.start(),
      s.grow(),
      s.min_h(0),
      s.scroll(),
      t.gap(t.Space4),
      ..styles.content
    ])
  let children = case footer {
    [] -> [body]
    _ -> [
      body,
      glui.column(footer)
        |> glui.style([s.stretch(), s.start(), t.gap(t.Space2), ..styles.footer]),
    ]
  }
  let children = case header {
    [] -> children
    _ -> [
      glui.column(header)
        |> glui.style([s.stretch(), s.start(), t.gap(t.Space2), ..styles.header]),
      ..children
    ]
  }
  glui.column(children)
  |> glui.id(id)
  |> glui.role("navigation")
  |> glui.label(label)
  |> glui.style([
    s.stretch(),
    s.start(),
    t.bg(t.Card),
    s.border_right_token(1, t.color_token(t.Border)),
    t.padding(t.Space2),
    t.gap(t.Space4),
    s.w_px(256),
    s.h_percent(100),
    ..styles.root
  ])
}

pub fn group(title: String, items: List(Node(msg))) -> Node(msg) {
  group_with(title, items, styles())
}

pub fn group_with(
  title: String,
  items: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let heading =
    glui.text(title)
    |> glui.style(control.compose(
      [
        s.align_left(),
        t.text(t.MutedForeground),
        t.padding(t.Space2),
        ..t.typography(t.TextXs, t.Normal, t.Medium)
      ],
      [],
      [],
      [],
      styles.group_label,
    ))
  glui.column([heading, ..items])
  |> glui.role("group")
  |> glui.label(title)
  |> glui.style([s.stretch(), s.start(), t.gap(t.Space1), ..styles.group])
}

pub fn item(
  id: String,
  icon: Option(String),
  label: String,
  active: Bool,
  disabled: Bool,
  on_press: msg,
) -> Node(msg) {
  item_with(id, icon, label, active, disabled, on_press, styles())
}

pub fn item_with(
  id: String,
  icon: Option(String),
  label: String,
  active: Bool,
  disabled: Bool,
  on_press: msg,
  styles: Styles,
) -> Node(msg) {
  let text =
    glui.text(label) |> glui.style([s.align_left(), s.truncate(), s.shrink()])
  let children = case icon {
    None -> [text]
    Some(name) -> {
      let side = t.icon_size(t.Sm)
      let icon =
        glui.column([])
        |> glui.attr("image", "icon:" <> name)
        |> glui.attr("a11y_hidden", "true")
        |> glui.style([s.w_px(side), s.h_px(side)])
      [icon, text]
    }
  }
  let variant = case active {
    True -> [
      t.bg(t.SelectedSurface),
      t.text(t.SelectedInk),
      s.weight(t.weight_value(t.Medium)),
    ]
    False -> [t.text(t.Foreground)]
  }
  let node =
    glui.row(children)
    |> glui.id(id)
    |> glui.role("link")
    |> glui.label(label)
    |> glui.selected(active)
    |> glui.disabled(disabled)
  let node = case disabled {
    True -> glui.tab_index(node, -1)
    False -> node |> glui.tab_index(0) |> glui.on("click", fn(_) { on_press })
  }
  glui.style(
    node,
    control.compose(
      [
        s.w_percent(100),
        s.min_w(0),
        s.start(),
        s.items_center(),
        t.gap(t.Space2),
        t.rounded(t.RadiusSm),
        t.corners(),
        s.text_px(t.text_px(t.TextSm)),
      ],
      variant,
      [s.h_px(t.control_height(t.Md)), t.padding_x(t.Space2)],
      [
        s.hover([t.bg(t.Accent), t.text(t.AccentForeground)]),
        s.active([t.bg(t.ControlPressed)]),
        ..control.interactions()
      ],
      styles.item,
    ),
  )
}
