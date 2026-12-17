import glui.{type CheckState, type Node}
import glui/headless/checkbox as headless
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    root: List(Style),
    indicator: List(Style),
    icon: List(Style),
    label: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles(root: [], indicator: [], icon: [], label: [])
}

pub fn checkbox(
  id: String,
  label: String,
  checked: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
) -> Node(msg) {
  checkbox_with(id, label, checked, disabled, on_change, styles())
}

pub fn checkbox_with(
  id: String,
  label: String,
  checked: Bool,
  disabled: Bool,
  on_change: fn(Bool) -> msg,
  styles: Styles,
) -> Node(msg) {
  let state = case checked {
    True -> glui.Checked
    False -> glui.Unchecked
  }
  let decorate = headless.root_bool(id, checked, disabled, on_change)
  decorate(view(state, [caption(label, styles)], styles))
}

pub fn checkbox_state(
  id: String,
  label: String,
  checked: CheckState,
  disabled: Bool,
  on_change: fn(CheckState) -> msg,
) -> Node(msg) {
  checkbox_state_with(id, label, checked, disabled, on_change, styles())
}

pub fn checkbox_state_with(
  id: String,
  label: String,
  checked: CheckState,
  disabled: Bool,
  on_change: fn(CheckState) -> msg,
  styles: Styles,
) -> Node(msg) {
  checkbox_content(
    id,
    checked,
    disabled,
    on_change,
    [caption(label, styles)],
    styles,
  )
}

pub fn checkbox_content(
  id: String,
  checked: CheckState,
  disabled: Bool,
  on_change: fn(CheckState) -> msg,
  content: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  headless.root(id, checked, disabled, on_change)(view(checked, content, styles))
}

fn caption(label: String, styles: Styles) -> Node(msg) {
  glui.style(glui.text(label), [
    s.align_left(),
    s.text_wrap(),
    s.min_w(0),
    s.shrink(),
    s.text_px(t.text_px(t.TextSm)),
    s.weight(t.weight_value(t.Medium)),
    ..styles.label
  ])
}

fn view(
  checked: CheckState,
  content: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let mark = case checked {
    glui.Unchecked -> []
    glui.Checked -> [
      glui.column([])
      |> glui.attr("image", "icon:check")
      |> glui.style([
        t.text(t.PrimaryForeground),
        s.w_px(14),
        s.h_px(14),
        s.enter_from([m.scale(50), m.opacity(0)], over: t.toggle),
        ..styles.icon
      ]),
    ]
    glui.Mixed -> [
      glui.style(glui.column([]), [
        t.bg(t.PrimaryForeground),
        s.w_px(10),
        s.h_px(2),
        s.enter_from([m.scale(50), m.opacity(0)], over: t.toggle),
        ..styles.icon
      ]),
    ]
  }
  let colors = case checked {
    glui.Unchecked -> [t.border(t.Input)]
    glui.Checked | glui.Mixed -> [t.bg(t.Primary), t.border(t.Primary)]
  }
  let indicator =
    glui.column(mark)
    |> glui.style(control.compose(
      [s.items_center(), s.center(), t.rounded(t.RadiusXs), t.corners()],
      colors,
      [s.w_px(16), s.h_px(16)],
      [s.transitions([m.Background, m.BorderColor], over: t.feedback)],
      styles.indicator,
    ))
  glui.row([indicator, ..content])
  |> glui.style([
    s.start(),
    s.items_center(),
    t.gap(t.Space2),
    t.rounded(t.RadiusXs),
    t.corners(),
    s.min_h(10),
    t.focus_visible(),
    s.disabled([s.opacity(50)]),
    ..styles.root
  ])
}
