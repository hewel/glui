//// Connect with glui/headless/dialog.alert_config for alert semantics and explicit dismissal only.

import gleam/list
import gleam/option.{None}
import glui.{type Node}
import glui/headless/dialog as h_dialog
import glui/style.{type Style} as s
import glui_shadcn/button
import glui_shadcn/dialog
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    backdrop: List(Style),
    content: List(Style),
    header: List(Style),
    title: List(Style),
    description: List(Style),
    footer: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [], [])
}

fn modal(styles: Styles) -> dialog.Styles {
  dialog.Styles(
    styles.backdrop,
    styles.content,
    styles.header,
    styles.title,
    styles.description,
    styles.footer,
    None,
  )
}

pub fn trigger(parts: h_dialog.Parts(msg), node: Node(msg)) -> Node(msg) {
  dialog.trigger(parts, node)
}

pub fn content(
  parts: h_dialog.Parts(msg),
  children: List(Node(msg)),
) -> Node(msg) {
  content_with(parts, children, styles())
}

pub fn content_with(
  parts: h_dialog.Parts(msg),
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  dialog.content_with(parts, children, modal(styles))
}

pub fn header(children: List(Node(msg))) -> Node(msg) {
  header_with(children, styles())
}

pub fn header_with(children: List(Node(msg)), styles: Styles) -> Node(msg) {
  dialog.header_with(children, modal(styles))
}

pub fn title(parts: h_dialog.Parts(msg), text: String) -> Node(msg) {
  dialog.title(parts, text)
}

pub fn title_with(
  parts: h_dialog.Parts(msg),
  text: String,
  styles: Styles,
) -> Node(msg) {
  dialog.title_with(parts, text, modal(styles))
}

pub fn description(parts: h_dialog.Parts(msg), text: String) -> Node(msg) {
  dialog.description(parts, text)
}

pub fn description_with(
  parts: h_dialog.Parts(msg),
  text: String,
  styles: Styles,
) -> Node(msg) {
  dialog.description_with(parts, text, modal(styles))
}

pub fn footer(children: List(Node(msg))) -> Node(msg) {
  dialog.footer(children)
}

pub fn footer_with(children: List(Node(msg)), styles: Styles) -> Node(msg) {
  dialog.footer_with(children, modal(styles))
}

pub fn action(label: String, on_press: msg) -> Node(msg) {
  button.button(label, on_press)
}

pub fn cancel(parts: h_dialog.Parts(msg), label: String) -> Node(msg) {
  let appearance =
    control.compose(
      [
        s.text_px(t.text_px(t.TextSm)),
        s.weight(t.weight_value(t.Medium)),
        ..control.chrome()
      ],
      [t.inner_border(t.Input), t.bg(t.Background), t.text(t.Foreground)],
      control.sizing(t.Md),
      [
        s.hover([t.bg(t.Accent)]),
        s.active([t.bg(t.ControlPressed)]),
        ..control.interactions()
      ]
        |> list.append(control.press()),
      [],
    )
  dialog.close(parts, glui.style(glui.button(label), appearance))
}
