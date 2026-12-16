import gleam/int
import gleam/list
import glui.{type Node}
import glui/data
import glui/i18n
import glui/style.{type Style} as s
import glui_shadcn/button
import glui_shadcn/tokens as t
import glui_shadcn/typography

pub type PaginationLabels {
  PaginationLabels(
    label: String,
    first: String,
    previous: String,
    next: String,
    last: String,
  )
}

pub fn pagination_symbols() -> PaginationLabels {
  PaginationLabels("", "«", "‹", "›", "»")
}

pub type Styles {
  Styles(
    root: List(Style),
    button: List(Style),
    number: List(Style),
    summary: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [])
}

/// Page numbers are localized and one-based; actions carry zero-based indexes.
pub fn pagination(
  id: String,
  locale: i18n.Locale,
  labels: PaginationLabels,
  page: data.Page,
  on_page: fn(Int) -> msg,
) -> Node(msg) {
  pagination_with(id, locale, labels, page, on_page, styles())
}

pub fn pagination_with(
  id: String,
  locale: i18n.Locale,
  labels: PaginationLabels,
  page: data.Page,
  on_page: fn(Int) -> msg,
  styles: Styles,
) -> Node(msg) {
  let end = int.max(0, page.count - 1)
  let current = int.min(page.count, page.index + 1)
  let control = fn(suffix, label, target) {
    let index = int.clamp(target, 0, end)
    button.button_with(
      button.Config(
        id <> "-" <> suffix,
        button.Ghost,
        button.DefaultSize(t.Sm),
        index == page.index,
        on_page(index),
        [glui.text(label)],
      ),
      button.Styles(styles.button, []),
    )
  }
  let numbers =
    [-1, 0, 1]
    |> list.filter_map(fn(delta) {
      let index = page.index + delta
      case index >= 0 && index < page.count {
        False -> Error(Nil)
        True ->
          Ok(
            control(
              "page-" <> int.to_string(index + 1),
              i18n.format_int(locale, index + 1),
              index,
            )
            |> glui.selected(index == page.index)
            |> glui.style([
              s.tabular_nums(),
              s.selected([t.bg(t.SelectedSurface), t.text(t.SelectedInk)]),
              ..styles.number
            ]),
          )
      }
    })
  let summary =
    typography.muted(
      i18n.format_int(locale, current)
      <> " / "
      <> i18n.format_int(locale, page.count),
    )
    |> glui.style([
      s.tabular_nums(),
      t.padding_x(t.Space2),
      s.nowrap(),
      ..styles.summary
    ])
  let nav =
    glui.row([
      control("first", labels.first, 0),
      control("previous", labels.previous, page.index - 1),
      ..list.append(numbers, [
        summary,
        control("next", labels.next, page.index + 1),
        control("last", labels.last, end),
      ])
    ])
    |> glui.id(id)
    |> glui.role("navigation")
    |> glui.style([
      s.items_center(),
      s.start(),
      t.gap(t.Space1),
      s.wrap(),
      ..styles.root
    ])
  case labels.label {
    "" -> nav
    label -> glui.label(nav, label)
  }
}
