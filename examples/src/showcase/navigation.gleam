import gleam/int
import gleam/list
import gleam/option.{Some}
import glui
import glui/data
import glui/headless/accordion as mode
import glui/headless/collection.{Item}
import glui/i18n
import glui/style as s
import glui_shadcn/accordion
import glui_shadcn/breadcrumb
import glui_shadcn/collapsible
import glui_shadcn/layout.{column, grid, row}
import glui_shadcn/pagination
import glui_shadcn/scroll_area
import glui_shadcn/tabs
import glui_shadcn/typography.{code, heading, muted, text}
import showcase/state.{
  type NavigationValues, Expanded, Forms, Multiple, Navigate, Overview, Page,
  Single, Tab, Vertical,
}

fn vertical(selected: String) {
  let items = [Item("text", "Text", False), Item("code", "Code", False)]
  let parts =
    tabs.connect(
      "vertical",
      items,
      Some(selected),
      glui.Vertical,
      False,
      True,
      Vertical,
    )
  row([
    tabs.list(parts, list.map(items, tabs.trigger(parts, _))),
    tabs.panel(parts, selected, [
      case selected {
        "text" -> text("Plain text")
        _ -> code("text(\"Plain text\")")
      },
    ])
      |> glui.style([s.basis_px(0), s.grow()]),
  ])
  |> glui.style([s.gap(4)])
}

fn pair(left, right) {
  grid(2, [left, right])
  |> glui.style([s.gap(6), s.at_max_width(860, [s.grid(1)])])
}

pub fn view(n: NavigationValues) {
  let sections = [
    #(Item("keys", "Keyboard controls", False), [
      muted("Use the arrow keys to move between headings."),
    ]),
    #(Item("toggle", "Opening a panel", False), [
      muted("Press Enter or Space to toggle the panel."),
    ]),
  ]
  let assert Ok(locale) = i18n.parse("en")
  let page = data.page(120, n.page, 10)
  column([
    heading(3, "Tabs"),
    pair(
      tabs.tabs(
        "example",
        [Item("preview", "Preview", False), Item("source", "Source", False)],
        Some(n.tab),
        Tab,
        case n.tab {
          "preview" -> text("Hello, world!")
          _ -> code("text(\"Hello, world!\")")
        },
      ),
      vertical(n.vertical),
    ),
    pair(
      column([
        heading(4, "Single accordion"),
        accordion.accordion(
          "single",
          sections,
          n.single,
          mode.Single(True),
          Single,
        ),
      ])
        |> glui.style([s.gap(2)]),
      column([
        heading(4, "Multiple accordion"),
        accordion.accordion(
          "multiple",
          sections,
          n.multiple,
          mode.Multiple,
          Multiple,
        ),
      ])
        |> glui.style([s.gap(2)]),
    ),
    collapsible.collapsible(
      "details",
      "Collapsible",
      n.expanded,
      False,
      Expanded,
      [text("Additional details are visible.")],
    ),
    heading(3, "Breadcrumb"),
    breadcrumb.breadcrumb("Example path", [
      breadcrumb.Link("home", "Overview", Navigate(Overview)),
      breadcrumb.Ellipsis,
      breadcrumb.Link("inputs", "Inputs & Forms", Navigate(Forms)),
      breadcrumb.Current("Navigation"),
    ]),
    heading(3, "Pagination"),
    pagination.pagination(
      "pages",
      locale,
      pagination.pagination_symbols(),
      page,
      Page,
    ),
    heading(3, "Scroll area"),
    scroll_area.scroll_area_with(
      "page-items",
      list.map(data.page_items(page, fn(i) { i + 1 }), fn(i) {
        text("Item " <> int.to_string(i)) |> glui.style([s.py(2), s.px(4)])
      }),
      scroll_area.bordered(),
    )
      |> glui.style([s.h(36)]),
  ])
  |> glui.style([s.gap(5)])
}
