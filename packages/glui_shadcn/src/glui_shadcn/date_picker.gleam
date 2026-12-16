import gleam/option.{type Option, None}
import glui.{type Node}
import glui/date.{type Date}
import glui/headless/popover as h_popover
import glui/style.{type Style} as s
import glui_shadcn/calendar
import glui_shadcn/internal/control
import glui_shadcn/popover
import glui_shadcn/tokens as t

pub type Styles {
  Styles(
    trigger: List(Style),
    popover: popover.Styles,
    calendar: calendar.Styles,
  )
}

pub fn styles() -> Styles {
  Styles([], popover.styles(), calendar.styles())
}

pub fn inline(
  id: String,
  label: String,
  value: Date,
  on_change: fn(Date) -> msg,
) -> Node(msg) {
  calendar.calendar(id, label, value, on_change)
}

pub fn date_picker(
  parts: h_popover.Parts(msg),
  id: String,
  label: String,
  value: Date,
  on_change: fn(Date) -> msg,
) -> Node(msg) {
  date_picker_with(parts, id, label, value, on_change, None, None, styles())
}

pub fn date_picker_with(
  parts: h_popover.Parts(msg),
  id: String,
  label: String,
  value: Date,
  on_change: fn(Date) -> msg,
  min: Option(Date),
  max: Option(Date),
  styles: Styles,
) -> Node(msg) {
  let text = date.to_string(value)
  let side = t.icon_size(t.Sm)
  let icon =
    glui.column([])
    |> glui.attr("image", "icon:calendar")
    |> glui.attr("a11y_hidden", "true")
    |> glui.style([s.w_px(side), s.h_px(side)])
  let trigger =
    glui.row([icon, glui.text(text)])
    |> glui.role("button")
    |> glui.tab_index(0)
    |> glui.label(label <> " " <> text)
    |> glui.style(control.compose(
      control.chrome(),
      [
        s.start(),
        t.border(t.Input),
        t.bg(t.Background),
        t.text(t.Foreground),
        s.text_px(t.text_px(t.TextSm)),
        s.tabular_nums(),
      ],
      control.sizing(t.Md),
      [s.hover([t.bg(t.Accent)]), t.focus_visible()],
      styles.trigger,
    ))
  let opener = popover.trigger(parts, trigger)
  case h_popover.parts_mounted(parts) {
    False -> glui.column([opener])
    True -> {
      let body =
        calendar.calendar_with(
          id,
          label,
          value,
          min,
          max,
          on_change,
          styles.calendar,
        )
      glui.column([
        opener,
        popover.content_with(parts, [body], styles.popover) |> glui.label(label),
      ])
    }
  }
  |> glui.style([s.items_start(), s.start()])
}
