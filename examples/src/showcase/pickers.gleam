import gleam/option.{None, Some}
import glui
import glui/assets
import glui/color
import glui/date
import glui/headless/popover
import glui/headless/ui
import glui/style as s
import glui/time
import glui_shadcn/avatar
import glui_shadcn/calendar
import glui_shadcn/color_picker
import glui_shadcn/date_picker
import glui_shadcn/layout.{column, grid, row}
import glui_shadcn/markdown
import glui_shadcn/textarea
import glui_shadcn/time_picker
import glui_shadcn/tokens as t
import glui_shadcn/typography.{heading, muted, text}
import showcase/state.{
  type Media, Clock, Color, DatePopup, Day, Hex, Pick, Source, Ui,
}

fn preset(hour) {
  let assert Ok(value) = time.new(hour, 0)
  value
}

// The avatar labels its accessible container. Label the raster separately
// so the native image assertion checks the actual clipped image.
fn label_image(node: glui.Node(msg)) -> glui.Node(msg) {
  case node {
    glui.Styled(child, styles) -> glui.Styled(label_image(child), styles)
    glui.Decorated(child, attr) -> glui.Decorated(label_image(child), attr)
    glui.Row([image]) -> glui.row([glui.label(image, "Tidal chart image")])
    _ -> node
  }
}

fn avatars() {
  let src = assets.path("assets/tidal-chart.svg")
  row([
    avatar.avatar(Some(src), "TC", "Tidal chart", t.Lg) |> label_image(),
    text("Image"),
    avatar.avatar(None, "AM", "Alex Morgan", t.Lg),
    text("Initials"),
  ])
  |> glui.style([s.gap(4), s.wrap()])
}

pub fn view(p: Media, store) {
  let parts = ui.popover(store, DatePopup, popover.config("date"), Ui)
  let swatches = [
    color.from_rgb(37, 99, 235),
    color.from_rgb(13, 148, 136),
    color.from_rgb(202, 138, 4),
    color.from_rgb(225, 29, 72),
    color.from_rgb(24, 24, 27),
  ]
  let preview = case p.preview {
    Ok(doc) -> markdown.view(doc)
    Error(_) -> muted("Could not render this document.")
  }
  column([
    grid(2, [
      column([
        heading(3, "Calendar"),
        calendar.calendar("day", "Calendar", p.day, Day),
        muted("Selected: " <> date.to_string(p.day)),
      ])
        |> glui.style([s.gap(3), s.items_start()]),
      column([
        heading(3, "Date picker"),
        date_picker.date_picker(parts, "pick", "Choose a date", p.day, Pick),
        heading(3, "Time picker"),
        time_picker.time_picker(
          "time",
          "Choose a time",
          p.clock,
          [preset(9), preset(12), preset(15)],
          False,
          Clock,
        ),
        heading(3, "Color picker"),
        color_picker.color_picker_text(
          "color",
          "Choose a color",
          p.hex,
          p.color,
          swatches,
          False,
          Hex,
          Color,
          color_picker.styles(),
        ),
        case color.parse(p.hex) {
          Ok(_) -> muted(color.to_string(p.color))
          Error(_) -> text("Enter a color as #RRGGBB.")
        },
      ])
        |> glui.style([s.gap(3)]),
    ])
      |> glui.style([s.gap(6), s.at_max_width(930, [s.grid(1)])]),
    heading(3, "Avatars"),
    avatars(),
    heading(3, "Markdown"),
    grid(2, [
      textarea.textarea_with(
        textarea.Config(
          ..textarea.config("markdown", "Markdown source", p.source, Source),
          rows: 8,
          min_height: 180,
        ),
        textarea.styles(),
      ),
      preview,
    ])
      |> glui.style([s.gap(6), s.at_max_width(900, [s.grid(1)])]),
  ])
  |> glui.style([s.gap(4)])
}
