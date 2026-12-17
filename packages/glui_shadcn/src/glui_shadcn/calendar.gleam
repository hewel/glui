import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/order.{Gt, Lt}
import gleam/string
import glui.{type Node}
import glui/date.{type Date}
import glui/style.{type Style} as s
import glui_shadcn/button
import glui_shadcn/internal/control
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    root: List(Style),
    header: List(Style),
    month_label: List(Style),
    nav_button: List(Style),
    weekday_row: List(Style),
    weekday: List(Style),
    grid: List(Style),
    day: List(Style),
    day_selected: List(Style),
    day_outside: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [], [], [], [], [], [])
}

pub fn calendar(
  id: String,
  label: String,
  value: Date,
  on_change: fn(Date) -> msg,
) -> Node(msg) {
  calendar_with(id, label, value, None, None, on_change, styles())
}

// Fixed-width ISO dates sort chronologically. Format the bounds once per view.
fn bound(limit: Option(Date), direction: order.Order) -> fn(String) -> Bool {
  case limit {
    None -> fn(_) { False }
    Some(day) -> {
      let iso = date.to_string(day)
      fn(text) { string.compare(text, iso) == direction }
    }
  }
}

/// Selection follows keyboard focus. Bounds are inclusive; Home and End stay
/// within the Monday–Sunday week unless a bound cuts it short.
pub fn calendar_with(
  id: String,
  label: String,
  value: Date,
  min: Option(Date),
  max: Option(Date),
  on_change: fn(Date) -> msg,
  styles: Styles,
) -> Node(msg) {
  let below = bound(min, Lt)
  let above = bound(max, Gt)
  let navigate = fn(day) {
    let iso = date.to_string(day)
    case below(iso), above(iso) {
      True, _ -> option.unwrap(min, day)
      _, True -> option.unwrap(max, day)
      _, _ -> day
    }
  }
  let value = navigate(value)
  let title = date.month_text(value)
  let previous = navigate(date.shift_month(value, -1))
  let next = navigate(date.shift_month(value, 1))
  let header =
    glui.row([
      button.icon_button(
        id <> "-previous",
        "chevron_left",
        "Previous month",
        button.Ghost,
        previous == value,
        on_change(previous),
      )
        |> glui.style(styles.nav_button),
      glui.text(title)
        |> glui.style([
          s.grow(),
          s.align_center(),
          s.tabular_nums(),
          s.weight(t.weight_value(t.Medium)),
          ..styles.month_label
        ]),
      button.icon_button(
        id <> "-next",
        "chevron_right",
        "Next month",
        button.Ghost,
        next == value,
        on_change(next),
      )
        |> glui.style(styles.nav_button),
    ])
    |> glui.style([
      s.w_percent(100),
      s.items_center(),
      s.between(),
      ..styles.header
    ])
  let weekdays =
    ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
    |> list.map(fn(name) {
      glui.text(name)
      |> glui.role("columnheader")
      |> glui.style([
        s.w_percent(100),
        s.h_px(28),
        s.align_center(),
        s.text_px(t.text_px(t.TextXs)),
        t.text(t.MutedForeground),
        ..styles.weekday
      ])
    })
    |> glui.row
    |> glui.role("row")
    |> glui.style([
      s.w_percent(100),
      s.grid(7),
      s.gap_x(1),
      ..styles.weekday_row
    ])
  let assert Ok(first) = date.with_day(value, 1)
  let offset = date.weekday(first)
  let last = date.days_in_month(value)
  // Keep six weeks mounted so the roving tab stop survives month changes.
  let days =
    int.range(from: 41, to: -1, with: [], run: fn(nodes, index) {
      let delta = index - offset
      let day = date.shift_day(first, delta)
      let outside = delta < 0 || delta >= last
      case outside && date.month_text(day) == title {
        True -> [glui.column([]), ..nodes]
        False -> {
          let iso = date.to_string(day)
          let disabled = below(iso) || above(iso)
          let selected = day == value
          let cell =
            glui.button(int.to_string(date.day(day)))
            |> glui.id(id <> "-" <> iso)
            |> glui.label(iso)
            |> glui.role("gridcell")
            |> glui.selected(selected)
            |> glui.disabled(disabled)
            |> glui.tab_index(case selected {
              True -> 0
              False -> -1
            })
          let cell = case disabled {
            True -> cell
            False -> glui.on_click(cell, on_change(day))
          }
          let state = case selected, outside {
            True, _ -> [
              t.bg(t.Primary),
              t.text(t.PrimaryForeground),
              ..styles.day_selected
            ]
            _, True -> [t.text(t.MutedForeground), ..styles.day_outside]
            _, _ -> []
          }
          let paint = [
            s.w_percent(100),
            s.h_px(36),
            s.p(0),
            s.align_center(),
            s.tabular_nums(),
            t.rounded(t.RadiusSm),
            t.corners(),
            s.hover([t.bg(t.Accent), t.text(t.AccentForeground)]),
            t.focus_visible(),
            control.feedback(),
            s.disabled([s.opacity(40)]),
            ..list.append(styles.day, state)
          ]
          [glui.style(cell, paint), ..nodes]
        }
      }
    })
  let grid =
    glui.column(days)
    |> glui.role("grid")
    |> glui.label(label <> " " <> title)
    |> glui.roving(True)
    |> glui.style([
      s.w_percent(100),
      s.grid(7),
      s.gap_x(1),
      s.gap_y(1),
      ..styles.grid
    ])
    |> glui.listen_keys(
      [
        "ArrowLeft",
        "ArrowRight",
        "ArrowUp",
        "ArrowDown",
        "Home",
        "End",
        "PageUp",
        "PageDown",
      ],
      fn(key) {
        let target = case key {
          "ArrowLeft" -> date.shift_day(value, -1)
          "ArrowRight" -> date.shift_day(value, 1)
          "ArrowUp" -> date.shift_day(value, -7)
          "ArrowDown" -> date.shift_day(value, 7)
          "Home" -> date.shift_day(value, -date.weekday(value))
          "End" -> date.shift_day(value, 6 - date.weekday(value))
          "PageUp" -> previous
          "PageDown" -> next
          _ -> value
        }
        #(on_change(navigate(target)), True)
      },
    )
  glui.column([header, weekdays, grid])
  |> glui.id(id)
  |> glui.style([
    s.stretch(),
    s.start(),
    s.w_px(7 * 36 + 6 * 4),
    t.gap(t.Space2),
    t.text(t.Foreground),
    s.text_px(t.text_px(t.TextSm)),
    ..styles.root
  ])
}
