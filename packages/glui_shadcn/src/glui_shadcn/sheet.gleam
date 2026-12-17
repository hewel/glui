//// Place content in a viewport-sized root stack.

import gleam/option.{type Option, Some}
import glui.{type Node}
import glui/headless/dialog as h_dialog
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/dialog
import glui_shadcn/tokens as t

pub type Side {
  Left
  Right
  Top
  Bottom
}

pub type Styles {
  Styles(
    backdrop: List(Style),
    content: List(Style),
    header: List(Style),
    title: List(Style),
    description: List(Style),
    footer: List(Style),
    close_button: Option(List(Style)),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [], [], Some([]))
}

fn modal(styles: Styles) -> dialog.Styles {
  dialog.Styles(
    styles.backdrop,
    styles.content,
    styles.header,
    styles.title,
    styles.description,
    styles.footer,
    styles.close_button,
  )
}

pub fn trigger(parts: h_dialog.Parts(msg), node: Node(msg)) -> Node(msg) {
  dialog.trigger(parts, node)
}

pub fn close(parts: h_dialog.Parts(msg), node: Node(msg)) -> Node(msg) {
  dialog.close(parts, node)
}

pub fn content(
  parts: h_dialog.Parts(msg),
  side: Side,
  children: List(Node(msg)),
) -> Node(msg) {
  content_with(parts, side, children, styles())
}

pub fn content_with(
  parts: h_dialog.Parts(msg),
  side: Side,
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  let border = t.color_token(t.Border)
  let #(alignment, edge, offset) = case side {
    Left -> #(
      s.items_start(),
      s.border_right_token(1, border),
      m.translate_inline_percent(-100),
    )
    Right -> #(
      s.items_end(),
      s.border_left_token(1, border),
      m.translate_inline_percent(100),
    )
    Top -> #(
      s.start(),
      s.border_bottom_token(1, border),
      m.translate_percent(0, -100),
    )
    Bottom -> #(
      s.end(),
      s.border_top_token(1, border),
      m.translate_percent(0, 100),
    )
  }
  let motion = [
    s.enter_from([offset], over: t.enter),
    s.exit_to([offset], over: t.exit),
  ]
  let shape = case side {
    Left | Right -> [
      edge,
      s.h_percent(100),
      s.min_w(72),
      s.max_w(112),
      s.at_max_width(448, [s.min_w_percent(75), s.max_w_percent(100)]),
      ..motion
    ]
    Top | Bottom -> [edge, s.w_percent(100), s.max_h_percent(100), ..motion]
  }
  dialog.panel(parts, children, modal(styles), [alignment], shape)
}

pub fn header(children: List(Node(msg))) -> Node(msg) {
  dialog.header(children)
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
