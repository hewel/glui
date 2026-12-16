//// Place content in a viewport-sized root stack, alongside the application.

import gleam/list
import gleam/option.{type Option, None, Some}
import glui.{type Node}
import glui/headless/dialog as h_dialog
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/card
import glui_shadcn/tokens as t

/// Set close_button to None to supply your own close control.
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

pub fn trigger(parts: h_dialog.Parts(msg), node: Node(msg)) -> Node(msg) {
  h_dialog.trigger(parts)(node)
}

pub fn close(parts: h_dialog.Parts(msg), node: Node(msg)) -> Node(msg) {
  h_dialog.close(parts)(node)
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
  panel(
    parts,
    children,
    styles,
    [s.center(), s.items_center(), t.padding(t.Space4)],
    [
      s.min_w(80),
      s.max_w(128),
      s.max_h_percent(100),
      s.at_max_width(544, [s.min_w(0), s.max_w_percent(100)]),
      t.rounded(t.RadiusLg),
      t.corners(),
      t.border(t.Border),
    ],
  )
}

/// Set exit to presence.AfterMotion to fade the backdrop and panel together.
pub fn animated_content(
  parts: h_dialog.Parts(msg),
  children: List(Node(msg)),
) -> Node(msg) {
  animated_content_with(parts, children, styles())
}

pub fn animated_content_with(
  parts: h_dialog.Parts(msg),
  children: List(Node(msg)),
  styles: Styles,
) -> Node(msg) {
  content_with(
    parts,
    children,
    Styles(
      ..styles,
      backdrop: [
        s.enter_from([m.opacity(0)], over: t.enter),
        s.exit_to([m.opacity(0)], over: t.exit),
        ..styles.backdrop
      ],
      content: [
        s.transform_origin(s.OriginPercent(50, 50)),
        s.enter_from([m.scale(96)], over: t.enter),
        s.exit_to([m.scale(98)], over: t.exit),
        ..styles.content
      ],
    ),
  )
}

@internal
pub fn panel(
  parts: h_dialog.Parts(msg),
  children: List(Node(msg)),
  styles: Styles,
  alignment: List(Style),
  shape: List(Style),
) -> Node(msg) {
  use decorate <- h_dialog.surface(parts)
  let children = case styles.close_button {
    None -> children
    Some(overrides) -> {
      let inset = t.space_px(t.Space2)
      let x =
        close_icon("Close", [
          s.absolute(),
          s.top(inset),
          s.right(inset),
          ..overrides
        ])
      list.append(children, [close(parts, x)])
    }
  }
  let base = [
    s.stretch(),
    s.start(),
    s.scroll(),
    t.padding(t.Space6),
    t.gap(t.Space4),
    t.bg(t.Background),
    t.text(t.Foreground),
    ..t.elevation(t.ElevationLg)
  ]
  let body =
    glui.column(children)
    |> glui.style(list.append(base, list.append(shape, styles.content)))
  glui.column([decorate(body)])
  |> glui.style([
    s.absolute(),
    s.inset(0, 0, 0, 0),
    s.bg_token("scrim"),
    ..list.append(alignment, styles.backdrop)
  ])
}

@internal
pub fn close_icon(label: String, overrides: List(Style)) -> Node(msg) {
  let size = t.icon_size(t.Sm)
  let icon =
    glui.column([])
    |> glui.attr("image", "icon:close")
    |> glui.attr("a11y_hidden", "true")
    |> glui.style([s.w_px(size), s.h_px(size)])
  glui.row([icon])
  |> glui.role("button")
  |> glui.label(label)
  |> glui.tab_index(0)
  |> glui.style([
    s.items_center(),
    s.center(),
    t.padding(t.Space2),
    t.rounded(t.RadiusSm),
    t.corners(),
    t.text(t.MutedForeground),
    s.hover([t.bg(t.Accent), t.text(t.Foreground)]),
    t.focus_visible(),
    ..overrides
  ])
}

pub fn header(children: List(Node(msg))) -> Node(msg) {
  header_with(children, styles())
}

pub fn header_with(children: List(Node(msg)), styles: Styles) -> Node(msg) {
  glui.column(children)
  |> glui.style([
    s.stretch(),
    s.start(),
    s.padding(0, 32, 0, 0),
    t.gap(t.Space1),
    ..styles.header
  ])
}

pub fn title(parts: h_dialog.Parts(msg), text: String) -> Node(msg) {
  title_with(parts, text, styles())
}

pub fn title_with(
  parts: h_dialog.Parts(msg),
  text: String,
  styles: Styles,
) -> Node(msg) {
  let typography = t.typography(t.TextLg, t.Tight, t.Semibold)
  h_dialog.title(parts)(
    glui.style(glui.text(text), [
      s.align_left(),
      s.text_wrap(),
      ..list.append(typography, styles.title)
    ]),
  )
}

pub fn description(parts: h_dialog.Parts(msg), text: String) -> Node(msg) {
  description_with(parts, text, styles())
}

pub fn description_with(
  parts: h_dialog.Parts(msg),
  text: String,
  styles: Styles,
) -> Node(msg) {
  h_dialog.description(parts)(card.description_with(
    text,
    card.Styles(..card.styles(), description: styles.description),
  ))
}

pub fn footer(children: List(Node(msg))) -> Node(msg) {
  footer_with(children, styles())
}

pub fn footer_with(children: List(Node(msg)), styles: Styles) -> Node(msg) {
  glui.row(children)
  |> glui.style([
    s.end(),
    s.items_center(),
    s.wrap(),
    t.gap(t.Space2),
    ..styles.footer
  ])
}
