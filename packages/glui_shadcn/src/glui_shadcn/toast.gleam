//// Place the toaster in the viewport root stack. Urgency belongs to the
//// headless entry and is independent of visual tone.

import gleam/list
import gleam/option.{type Option, None, Some}
import glui.{type Node}
import glui/headless/toast as h_toast
import glui/motion as m
import glui/style.{type Style} as s
import glui_shadcn/dialog
import glui_shadcn/tokens as t

pub type Tone {
  Default
  Info
  Success
  Warning
  Destructive
}

pub type ToastData {
  ToastData(title: String, description: Option(String), tone: Tone)
}

pub type Styles {
  Styles(
    region: List(Style),
    item: List(Style),
    title: List(Style),
    description: List(Style),
    close_button: List(Style),
  )
}

pub fn styles() -> Styles {
  Styles([], [], [], [], [])
}

pub fn toaster(
  id: String,
  label: String,
  state: h_toast.State(ToastData),
  on_event: fn(h_toast.Event(ToastData)) -> msg,
) -> Node(msg) {
  toaster_with(id, label, state, on_event, fn(entry) { entry.data }, styles())
}

/// Project only visible entries into display data, retaining the original event type.
pub fn toaster_with(
  id: String,
  label: String,
  state: h_toast.State(data),
  on_event: fn(h_toast.Event(data)) -> msg,
  display: fn(h_toast.Entry(data)) -> ToastData,
  styles: Styles,
) -> Node(msg) {
  let inset = t.space_px(t.Space4)
  let region =
    glui.keyed_list_by(
      h_toast.visible(state),
      fn(entry) { entry.id },
      fn(entry) { item(entry, display(entry), on_event, styles) },
    )
    |> glui.style([
      s.absolute(),
      s.right(inset),
      s.bottom(inset),
      s.max_w_percent(90),
      s.items_end(),
      t.gap(t.Space3),
      s.flip(over: t.toggle),
      ..styles.region
    ])
  h_toast.region(id, label)(region)
}

fn item(
  entry: h_toast.Entry(data),
  data: ToastData,
  on_event: fn(h_toast.Event(data)) -> msg,
  styles: Styles,
) -> Node(msg) {
  let #(surface, ink) = case data.tone {
    Default -> #(t.Popover, t.PopoverForeground)
    Info -> #(t.InfoSurface, t.InfoInk)
    Success -> #(t.SuccessSurface, t.SuccessInk)
    Warning -> #(t.WarningSurface, t.WarningInk)
    Destructive -> #(t.DestructiveSurface, t.Destructive)
  }
  let title =
    glui.text(data.title)
    |> glui.style([
      s.align_left(),
      s.text_wrap(),
      t.text(ink),
      ..list.append(t.typography(t.TextSm, t.Snug, t.Semibold), styles.title)
    ])
  let lines = case data.description {
    None -> [title]
    Some(text) -> {
      let color = case data.tone {
        Default -> t.MutedForeground
        _ -> ink
      }
      let description =
        glui.text(text)
        |> glui.style([
          s.align_left(),
          s.text_wrap(),
          t.text(color),
          ..list.append(
            t.typography(t.TextSm, t.Normal, t.Regular),
            styles.description,
          )
        ])
      [title, description]
    }
  }
  let copy =
    glui.column(lines)
    |> glui.style([
      s.stretch(),
      s.start(),
      s.grow(),
      s.shrink(),
      s.min_w(0),
      t.gap(t.Space1),
    ])
  let dismiss =
    dialog.close_icon("Dismiss", styles.close_button)
    |> glui.on_click(on_event(h_toast.Dismiss(entry.id)))
  let base = [
    s.min_w(64),
    s.max_w(104),
    s.at_max_width(464, [s.min_w(0), s.max_w_percent(100)]),
    s.w_percent(100),
    s.start(),
    s.items_start(),
    t.gap(t.Space3),
    t.padding(t.Space4),
    t.rounded(t.RadiusMd),
    t.corners(),
    t.bg(surface),
    t.border(t.Border),
    s.enter_from([m.opacity(0), m.translate(0, 12), m.scale(98)], over: t.enter),
    ..t.elevation(t.ElevationMd)
  ]
  let row =
    glui.style(glui.row([copy, dismiss]), list.append(base, styles.item))
  h_toast.item(
    entry,
    on_event(h_toast.Pause(entry.id)),
    on_event(h_toast.Resume(entry.id)),
  )(row)
}
