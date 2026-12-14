import gleam/list
import glui
import glui/components/inputs
import glui/components/primitives.{control, focus_ring, selection_style}
import glui/components/slider
import glui/components/toggles
import glui/components/tooltip
import glui/i18n
import glui/style as s

pub type Emphasis {
  Primary
  Secondary
  Quiet
}

pub type Tone {
  Neutral
  Info
  Success
  Warning
  Danger
}

pub type Choice(value) {
  Choice(id: String, value: value, label: String, disabled: Bool)
}

pub fn box(children: List(glui.Node(msg))) -> glui.Node(msg) {
  primitives.box(children)
}

pub fn row(children: List(glui.Node(msg))) -> glui.Node(msg) {
  primitives.row(children)
}

pub fn column(children: List(glui.Node(msg))) -> glui.Node(msg) {
  primitives.column(children)
}

pub fn grid(columns: Int, children: List(glui.Node(msg))) -> glui.Node(msg) {
  primitives.grid(columns, children)
}

pub fn stack(children: List(glui.Node(msg))) -> glui.Node(msg) {
  primitives.stack(children)
}

pub fn spacer() -> glui.Node(msg) {
  primitives.spacer()
}

pub fn text(value: String) -> glui.Node(msg) {
  primitives.text(value)
}

pub fn muted(value: String) -> glui.Node(msg) {
  primitives.muted(value)
}

pub fn heading(value: String, level: Int) -> glui.Node(msg) {
  primitives.heading(value, level)
}

pub fn label(value: String) -> glui.Node(msg) {
  primitives.label(value)
}

pub fn link(id: String, title: String, message: msg) -> glui.Node(msg) {
  glui.button(title)
  |> glui.on_click(message)
  |> control(id, "link", title, False)
  |> glui.style([
    s.h_px(28),
    s.px(0),
    s.align_left(),
    s.text_px(13),
    s.weight(600),
    s.text_token("accent"),
    s.hover([s.text_token("accent_hover")]),
    s.active([s.text_token("accent_pressed")]),
    s.rounded_px(4),
    s.focus_visible([s.ring_token(2, 3, "focus_ring")]),
  ])
}

pub fn button(
  id: String,
  title: String,
  emphasis: Emphasis,
  disabled: Bool,
  message: msg,
) -> glui.Node(msg) {
  glui.button(title)
  |> glui.on_click(message)
  |> control(id, "button", title, disabled)
  |> glui.style(action_styles(emphasis))
}

pub fn compact_button(
  id: String,
  title: String,
  emphasis: Emphasis,
  disabled: Bool,
  message: msg,
) -> glui.Node(msg) {
  button(id, title, emphasis, disabled, message)
  |> glui.style([s.h_px(32), s.px(2), s.text_px(13), s.rounded_px(7)])
}

pub fn icon_button(
  id: String,
  name: String,
  title: String,
  disabled: Bool,
  message: msg,
) -> glui.Node(msg) {
  row([icon(name, "")])
  |> glui.on("click", fn(_) { message })
  |> control(id, "button", title, disabled)
  |> glui.style(action_styles(Quiet))
  |> glui.style([s.w_px(32), s.h_px(32), s.p(1), s.center()])
}

pub fn button_group(
  title: String,
  buttons: List(glui.Node(msg)),
) -> glui.Node(msg) {
  row(buttons)
  |> glui.attr("role", "group")
  |> glui.label(title)
  |> glui.style([s.gap(2), s.wrap()])
}

pub fn action_styles(emphasis: Emphasis) -> List(s.Style) {
  let colors = case emphasis {
    Primary -> [
      s.bg_token("accent"),
      s.text_token("on_accent"),
      s.weight(600),
      s.hover([s.bg_token("accent_hover")]),
      s.active([s.bg_token("accent_pressed")]),
    ]
    Secondary -> [
      s.bg_token("panel"),
      s.text_token("text"),
      s.border_px_token(1, "border"),
      s.hover([s.bg_token("hover")]),
      s.active([s.bg_token("control_pressed")]),
    ]
    Quiet -> [
      s.text_token("muted"),
      s.hover([s.bg_token("hover"), s.text_token("text")]),
      s.active([s.bg_token("control_pressed")]),
    ]
  }
  [
    s.h_px(36),
    s.px(3),
    s.text_px(14),
    s.nowrap(),
    s.rounded_px(8),
    focus_ring(),
    case emphasis {
      Quiet -> s.disabled([s.text_token("disabled_ink")])
      _ -> s.disabled([s.bg_token("disabled"), s.text_token("disabled_ink")])
    },
    ..colors
  ]
}

pub fn input(
  id: String,
  title: String,
  value: String,
  placeholder hint: String,
  disabled disabled: Bool,
  invalid invalid: Bool,
  change change: fn(String) -> msg,
  submit submit: msg,
) -> glui.Node(msg) {
  inputs.input(id, title, value, hint, disabled, invalid, change, submit)
}

pub fn textarea(
  id: String,
  title: String,
  value: String,
  placeholder hint: String,
  disabled disabled: Bool,
  invalid invalid: Bool,
  change change: fn(String) -> msg,
  submit submit: msg,
) -> glui.Node(msg) {
  inputs.textarea(id, title, value, hint, disabled, invalid, change, submit)
}

pub fn number_input(
  id: String,
  title: String,
  value: String,
  placeholder hint: String,
  disabled disabled: Bool,
  invalid invalid: Bool,
  change change: fn(String) -> msg,
  submit submit: msg,
) -> glui.Node(msg) {
  inputs.number_input(id, title, value, hint, disabled, invalid, change, submit)
}

pub fn password_input(
  id: String,
  title: String,
  value: String,
  placeholder hint: String,
  disabled disabled: Bool,
  invalid invalid: Bool,
  change change: fn(String) -> msg,
  submit submit: msg,
) -> glui.Node(msg) {
  inputs.password_input(
    id,
    title,
    value,
    hint,
    disabled,
    invalid,
    change,
    submit,
  )
}

pub fn checkbox(
  id: String,
  title: String,
  checked: Bool,
  disabled: Bool,
  change: fn(Bool) -> msg,
) -> glui.Node(msg) {
  toggles.checkbox(id, title, checked, disabled, change)
}

pub fn radio(
  id: String,
  title: String,
  checked: Bool,
  disabled: Bool,
  message: msg,
) -> glui.Node(msg) {
  toggles.radio(id, title, checked, disabled, message)
}

pub fn switch(
  id: String,
  title: String,
  checked: Bool,
  disabled: Bool,
  change: fn(Bool) -> msg,
) -> glui.Node(msg) {
  toggles.switch(id, title, checked, disabled, change)
}

pub opaque type SelectState(value) {
  SelectState(value: value, cursor: value, open: Bool)
}

pub fn select_state(value: value) -> SelectState(value) {
  SelectState(value, value, False)
}

pub fn select_value(state: SelectState(value)) -> value {
  state.value
}

pub fn select(
  id: String,
  title: String,
  options: List(Choice(value)),
  state: SelectState(value),
  disabled: Bool,
  change: fn(SelectState(value)) -> msg,
) -> glui.Node(msg) {
  select_localized(i18n.english(), id, title, options, state, disabled, change)
}

pub fn select_localized(
  labels: i18n.Labels,
  id: String,
  title: String,
  options: List(Choice(value)),
  state: SelectState(value),
  disabled: Bool,
  change: fn(SelectState(value)) -> msg,
) -> glui.Node(msg) {
  let enabled = list.filter(options, fn(item) { !item.disabled })
  let display = case
    list.find(options, fn(item) { item.value == state.value })
  {
    Ok(item) -> item.label
    Error(_) -> labels.select_placeholder
  }
  let trigger =
    row([
      text(display)
        |> glui.style([
          s.text_token(case disabled {
            True -> "muted"
            False -> "text"
          }),
        ]),
      spacer(),
      icon("chevron_down", ""),
    ])
    |> control(
      id,
      "combobox",
      i18n.format(labels.control_value, [#("title", title), #("value", display)]),
      disabled || enabled == [],
    )
    |> glui.attr("a11y_expanded", case state.open {
      True -> "true"
      False -> "false"
    })
    |> glui.on("click", fn(_) { change(toggle_select(state)) })
    |> glui.on("expand", fn(_) { change(SelectState(..state, open: True)) })
    |> glui.on("collapse", fn(_) { change(select_state(state.value)) })
    |> glui.listen("key_down", False, fn(key) {
      let #(next, handled) = select_key(state, enabled, key)
      #(change(next), handled)
    })
    |> glui.on("blur", fn(_) { change(select_state(state.value)) })
    |> glui.style(action_styles(Secondary))
    |> glui.style([
      s.h_px(38),
      s.w_percent(100),
      s.border_token("border_input"),
    ])
  let children = case state.open && !disabled {
    False -> [trigger]
    True -> [
      trigger,
      column(
        list.map(options, fn(item) {
          compact_button(
            id <> "-" <> item.id,
            item.label,
            Quiet,
            item.disabled,
            change(select_state(item.value)),
          )
          |> glui.attr("role", "option")
          |> glui.attr("tab_index", "-1")
          |> glui.selected(item.value == state.cursor)
          |> glui.style([s.w_percent(100), s.align_left(), selection_style()])
        }),
      )
        |> glui.attr("role", "listbox")
        |> glui.label(title)
        |> glui.style([
          s.gap(1),
          s.p(1),
          s.absolute(),
          s.left(0),
          // 38px trigger, 2px ring offset, 2px ring and 4px clear space.
          s.top(46),
          s.w_percent(100),
          s.border_px_token(1, "border_subtle"),
          s.bg_token("elevated"),
          s.shadow_md(),
          s.shadow_md_contact(),
          s.rounded_px(10),
        ]),
    ]
  }
  stack(children)
  |> glui.style([s.h_px(38), s.w_percent(100), s.overflow_visible()])
}

fn toggle_select(state: SelectState(value)) -> SelectState(value) {
  SelectState(state.value, state.value, !state.open)
}

fn select_key(
  state: SelectState(value),
  options: List(Choice(value)),
  key: String,
) -> #(SelectState(value), Bool) {
  case key {
    "Enter" | "Space" ->
      case state.open {
        True -> #(select_state(state.cursor), True)
        False -> #(toggle_select(state), True)
      }
    "Escape" if state.open -> #(select_state(state.value), True)
    "Tab" | "Shift+Tab" if state.open -> #(select_state(state.value), False)
    "ArrowDown" | "ArrowUp" | "Home" | "End" -> #(
      SelectState(
        ..state,
        cursor: choice_step(options, state.cursor, key),
        open: True,
      ),
      True,
    )
    _ -> #(state, False)
  }
}

fn choice_step(
  options: List(Choice(value)),
  current: value,
  key: String,
) -> value {
  let ordered = case key {
    "ArrowLeft" | "ArrowUp" | "End" -> list.reverse(options)
    _ -> options
  }
  case ordered {
    [] -> current
    [first, ..] ->
      case key {
        "Home" | "End" -> first.value
        _ -> next_choice(ordered, current, first.value)
      }
  }
}

fn next_choice(
  options: List(Choice(value)),
  current: value,
  fallback: value,
) -> value {
  case options {
    [] -> fallback
    [first, second, ..] if first.value == current -> second.value
    [_, ..remaining] -> next_choice(remaining, current, fallback)
  }
}

/// The pointer surface has a fixed logical width so local pointer coordinates
/// and keyboard changes share the same clamped value range.
pub fn slider(
  id: String,
  title: String,
  min: Int,
  max: Int,
  value: Int,
  width: Int,
  disabled: Bool,
  change: fn(Int) -> msg,
) -> glui.Node(msg) {
  slider.slider(id, title, min, max, value, width, disabled, change)
}

pub fn progress(title: String, value: Int) -> glui.Node(msg) {
  primitives.progress(title, value)
}

pub fn spinner(title: String, phase: Int) -> glui.Node(msg) {
  primitives.spinner(title, phase)
}

pub fn image(source: String, description: String) -> glui.Node(msg) {
  primitives.image(source, description)
}

pub fn icon(name: String, description: String) -> glui.Node(msg) {
  primitives.icon(name, description)
}

pub fn avatar(initials: String, name: String) -> glui.Node(msg) {
  primitives.avatar(initials, name)
}

fn tone_tokens(tone: Tone) -> #(String, String, String) {
  case tone {
    Neutral -> #("disabled", "text", "info")
    Info -> #("info_surface", "info_ink", "info")
    Success -> #("success_surface", "success_ink", "check")
    Warning -> #("warning_surface", "warning_ink", "warning")
    Danger -> #("danger_surface", "danger", "warning")
  }
}

pub fn badge(value: String, tone: Tone) -> glui.Node(msg) {
  let #(surface, ink, _) = tone_tokens(tone)
  glui.text(value)
  |> glui.style([
    s.text_px(12),
    s.weight(500),
    s.padding(2, 8, 2, 8),
    s.rounded_px(6),
    s.bg_token(surface),
    s.text_token(ink),
    s.align_center(),
  ])
}

pub fn divider() -> glui.Node(msg) {
  primitives.divider()
}

/// A bordered section for fixed workspace columns on the same plane.
pub fn section(children: List(glui.Node(msg))) -> glui.Node(msg) {
  primitives.section(children)
}

pub fn card(children: List(glui.Node(msg))) -> glui.Node(msg) {
  primitives.card(children)
}

pub fn panel(children: List(glui.Node(msg))) -> glui.Node(msg) {
  primitives.panel(children)
}

pub fn scroll_area(
  title: String,
  height: Int,
  children: List(glui.Node(msg)),
) -> glui.Node(msg) {
  primitives.scroll_area(title, height, children)
}

pub fn segmented(node: glui.Node(msg)) -> glui.Node(msg) {
  node
  |> glui.style([
    s.gap(1),
    s.wrap(),
    s.p(1),
    s.bg_token("sunken"),
    s.rounded_px(10),
    s.border_px_token(1, "border_subtle"),
  ])
}

pub fn segment(node: glui.Node(msg), active: Bool) -> glui.Node(msg) {
  node
  |> glui.selected(active)
  |> glui.style([
    s.h_px(32),
    s.text_px(13),
    s.rounded_px(7),
    s.selected([
      s.bg_token("panel"),
      s.text_token("text"),
      s.weight(600),
    ]),
  ])
}

pub fn tabs(
  id: String,
  title: String,
  options: List(Choice(value)),
  selected: value,
  change: fn(value, String) -> msg,
) -> glui.Node(msg) {
  let enabled = list.filter(options, fn(item) { !item.disabled })
  row(
    list.map(options, fn(item) {
      let tab_id = id <> "-" <> item.id
      button(
        tab_id,
        item.label,
        Quiet,
        item.disabled,
        change(item.value, tab_id),
      )
      |> glui.attr("role", "tab")
      |> glui.attr("tab_index", case item.value == selected {
        True -> "0"
        False -> "-1"
      })
      |> segment(item.value == selected)
      |> glui.style([s.grow()])
      |> glui.listen("key_down", False, fn(key) {
        case key {
          "ArrowLeft" | "ArrowRight" | "Home" | "End" -> {
            let next = choice_step(enabled, item.value, key)
            case list.find(enabled, fn(choice) { choice.value == next }) {
              Ok(choice) -> #(change(next, id <> "-" <> choice.id), True)
              Error(_) -> #(change(selected, ""), False)
            }
          }
          _ -> #(change(selected, ""), False)
        }
      })
    }),
  )
  |> glui.attr("role", "tablist")
  |> glui.label(title)
  |> segmented()
}

pub fn breadcrumb(
  items: List(#(String, String, msg)),
  current: String,
) -> glui.Node(msg) {
  breadcrumb_localized(i18n.english(), items, current)
}

pub fn breadcrumb_localized(
  labels: i18n.Labels,
  items: List(#(String, String, msg)),
  current: String,
) -> glui.Node(msg) {
  let ancestors =
    list.flat_map(items, fn(item) {
      [link(item.0, item.1, item.2), icon("chevron_right", "")]
    })
  row(list.append(ancestors, [label(current) |> glui.selected(True)]))
  |> glui.attr("role", "navigation")
  |> glui.label(labels.breadcrumb)
  |> glui.style([s.gap(1), s.wrap()])
}

pub fn sidebar(
  title: String,
  header: glui.Node(msg),
  options: List(#(String, String, value)),
  selected: value,
  change: fn(value) -> msg,
  footer: glui.Node(msg),
) -> glui.Node(msg) {
  let items =
    list.map(options, fn(item) {
      button(item.0, item.1, Quiet, False, change(item.2))
      |> glui.selected(item.2 == selected)
      |> glui.style([
        s.align_left(),
        s.h_px(34),
        s.w_percent(100),
        selection_style(),
      ])
    })
  column([header, column(items) |> glui.style([s.gap(1)]), spacer(), footer])
  |> glui.attr("role", "navigation")
  |> glui.label(title)
  |> glui.style([
    s.p(4),
    s.gap(6),
    s.bg_token("subtle"),
    s.border_right_token(-1, "border_subtle"),
  ])
}

pub fn alert(tone: Tone, title: String, message: String) -> glui.Node(msg) {
  alert_localized(i18n.english(), tone, title, message)
}

pub fn alert_localized(
  labels: i18n.Labels,
  tone: Tone,
  title: String,
  message: String,
) -> glui.Node(msg) {
  let #(surface, ink, glyph) = tone_tokens(tone)
  row([
    icon(glyph, "") |> glui.style([s.text_token(ink)]),
    column([
      label(title) |> glui.style([s.text_token(ink)]),
      text(message) |> glui.style([s.text_wrap()]),
    ])
      |> glui.style([s.gap(1), s.min_w(0), s.grow()]),
  ])
  |> glui.attr("role", "alert")
  |> glui.label(
    i18n.format(labels.notification, [#("title", title), #("message", message)]),
  )
  |> glui.style([
    s.w_percent(100),
    s.p(3),
    s.rounded_px(10),
    s.start(),
    s.bg_token(surface),
  ])
}

pub type TooltipState =
  tooltip.TooltipState

pub fn tooltip_state() -> TooltipState {
  tooltip.tooltip_state()
}

pub fn tooltip(
  trigger: glui.Node(msg),
  value: String,
  state: TooltipState,
  change: fn(TooltipState) -> msg,
) -> glui.Node(msg) {
  tooltip.tooltip(trigger, value, state, change)
}

pub fn toast(
  tone: Tone,
  title: String,
  message: String,
  dismiss_id: String,
  dismiss: msg,
) -> glui.Node(msg) {
  toast_localized(i18n.english(), tone, title, message, dismiss_id, dismiss)
}

pub fn toast_localized(
  labels: i18n.Labels,
  tone: Tone,
  title: String,
  message: String,
  dismiss_id: String,
  dismiss: msg,
) -> glui.Node(msg) {
  let #(surface, ink, glyph) = tone_tokens(tone)
  row([
    icon(glyph, "") |> glui.style([s.text_token(ink)]),
    column([
      label(title) |> glui.style([s.text_token(ink)]),
      text(message) |> glui.style([s.text_wrap()]),
    ])
      |> glui.style([s.gap(1), s.grow(), s.min_w(0)]),
    icon_button(dismiss_id, "close", labels.close_notification, False, dismiss),
  ])
  |> glui.attr("role", "status")
  |> glui.label(
    i18n.format(labels.notification, [#("title", title), #("message", message)]),
  )
  |> glui.style([
    s.p(3),
    s.rounded_px(12),
    s.bg_token(surface),
    s.border_px_token(1, "border_subtle"),
    s.shadow_md(),
    s.shadow_md_contact(),
  ])
}
