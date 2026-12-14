import gleam/float
import gleam/int
import gleam/list
import gleam/string
import lusx
import lusx/style as s
import ui
import ui/canvas.{CubicTo, Point}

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

pub fn box(children: List(ui.Node(msg))) -> ui.Node(msg) {
  column(children)
}

pub fn row(children: List(ui.Node(msg))) -> ui.Node(msg) {
  ui.row(children) |> lusx.inline([s.gap(3), s.items_center(), s.start()])
}

pub fn column(children: List(ui.Node(msg))) -> ui.Node(msg) {
  ui.column(children) |> lusx.inline([s.gap(3), s.stretch(), s.start()])
}

pub fn grid(columns: Int, children: List(ui.Node(msg))) -> ui.Node(msg) {
  column(children)
  |> lusx.inline([s.grid(int.max(1, columns)), s.w_percent(100)])
}

pub fn stack(children: List(ui.Node(msg))) -> ui.Node(msg) {
  ui.column(children) |> lusx.inline([s.stack()])
}

pub fn spacer() -> ui.Node(msg) {
  ui.column([]) |> lusx.inline([s.grow()])
}

pub fn text(value: String) -> ui.Node(msg) {
  ui.text(value)
  |> lusx.inline([
    s.text_px(14),
    s.line_height(145),
    s.text_token("text"),
    s.align_left(),
  ])
}

pub fn muted(value: String) -> ui.Node(msg) {
  text(value) |> lusx.inline([s.text_px(13), s.text_token("muted")])
}

pub fn heading(value: String, level: Int) -> ui.Node(msg) {
  let size = case level {
    1 -> 24
    2 -> 18
    _ -> 15
  }
  text(value)
  |> ui.attr("role", "heading")
  |> ui.attr("a11y_level", int.to_string(int.clamp(level, 1, 6)))
  |> ui.label(value)
  |> lusx.inline([s.text_px(size), s.weight(600), s.line_height(130)])
}

pub fn label(value: String) -> ui.Node(msg) {
  text(value)
  |> ui.attr("role", "label")
  |> lusx.inline([s.text_px(13), s.weight(600)])
}

pub fn link(id: String, title: String, message: msg) -> ui.Node(msg) {
  ui.button(title)
  |> ui.on_click(message)
  |> control(id, "link", title, False)
  |> lusx.inline([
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
) -> ui.Node(msg) {
  ui.button(title)
  |> ui.on_click(message)
  |> control(id, "button", title, disabled)
  |> lusx.inline(action_styles(emphasis))
}

pub fn compact_button(
  id: String,
  title: String,
  emphasis: Emphasis,
  disabled: Bool,
  message: msg,
) -> ui.Node(msg) {
  button(id, title, emphasis, disabled, message)
  |> lusx.inline([s.h_px(32), s.px(2), s.text_px(13), s.rounded_px(7)])
}

pub fn icon_button(
  id: String,
  name: String,
  title: String,
  disabled: Bool,
  message: msg,
) -> ui.Node(msg) {
  row([icon(name, "")])
  |> ui.on("click", fn(_) { message })
  |> control(id, "button", title, disabled)
  |> lusx.inline(action_styles(Quiet))
  |> lusx.inline([s.w_px(32), s.h_px(32), s.p(1), s.center()])
}

pub fn button_group(
  title: String,
  buttons: List(ui.Node(msg)),
) -> ui.Node(msg) {
  row(buttons)
  |> ui.attr("role", "group")
  |> ui.label(title)
  |> lusx.inline([s.gap(2), s.wrap()])
}

fn control(
  node: ui.Node(msg),
  id: String,
  role: String,
  title: String,
  disabled: Bool,
) -> ui.Node(msg) {
  node
  |> ui.attr("id", id)
  |> ui.attr("role", role)
  |> ui.label(title)
  |> ui.attr("tab_index", "0")
  |> ui.disabled(disabled)
}

fn focus_ring() -> s.Style {
  s.focus_visible([s.ring_token(2, 2, "focus_ring")])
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
) -> ui.Node(msg) {
  editor(id, title, "", value, hint, disabled, invalid, change, submit)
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
) -> ui.Node(msg) {
  editor(id, title, "multiline", value, hint, disabled, invalid, change, submit)
  |> lusx.inline([s.h(24), s.text_wrap()])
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
) -> ui.Node(msg) {
  editor(id, title, "number", value, hint, disabled, invalid, change, submit)
  |> ui.listen("key_down", False, fn(key) {
    case key {
      "ArrowUp" -> #(change(step_number(value, 1)), True)
      "ArrowDown" -> #(change(step_number(value, -1)), True)
      _ -> #(change(value), False)
    }
  })
}

fn step_number(value: String, step: Int) -> String {
  case int.parse(value) {
    Ok(number) -> int.to_string(number + step)
    Error(_) ->
      case float.parse(value) {
        Ok(number) -> float.to_string(number +. int.to_float(step))
        Error(_) -> int.to_string(step)
      }
  }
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
) -> ui.Node(msg) {
  editor(id, title, "password", value, hint, disabled, invalid, change, submit)
}

fn editor(
  id: String,
  title: String,
  mode: String,
  value: String,
  hint: String,
  disabled: Bool,
  invalid: Bool,
  change: fn(String) -> msg,
  submit: msg,
) -> ui.Node(msg) {
  ui.input(value, placeholder: hint, on_change: change, submit: submit)
  |> control(
    id,
    case mode {
      "number" -> "spinbutton"
      _ -> "textbox"
    },
    title,
    disabled,
  )
  |> ui.attr("mode", mode)
  |> ui.invalid(invalid)
  |> lusx.inline([
    s.w_percent(100),
    s.h_px(38),
    s.px(3),
    s.py(2),
    s.text_px(14),
    s.align_left(),
    s.text_token("text"),
    s.bg_token("panel"),
    s.rounded_px(8),
    s.border_px_token(1, "border_input"),
    s.hover([s.border_token("border_strong")]),
    s.focus_visible([
      s.border_token("focus_ring"),
      s.ring_token(2, 2, "focus_ring"),
    ]),
    s.disabled([s.bg_token("disabled"), s.text_token("disabled_ink")]),
    s.invalid([s.border_token("danger")]),
  ])
}

pub fn checkbox(
  id: String,
  title: String,
  checked: Bool,
  disabled: Bool,
  change: fn(Bool) -> msg,
) -> ui.Node(msg) {
  let indicator = case checked {
    True ->
      icon("check", "")
      |> lusx.inline([s.w(4), s.h(4), s.text_token("on_accent")])
    False -> ui.column([])
  }
  toggle(
    id,
    "checkbox",
    title,
    checkbox_mark(indicator, checked, 5),
    checked,
    disabled,
    change(!checked),
  )
}

pub fn radio(
  id: String,
  title: String,
  checked: Bool,
  disabled: Bool,
  message: msg,
) -> ui.Node(msg) {
  let dot =
    ui.column([])
    |> lusx.inline([s.w(2), s.h(2), s.rounded_px(4), s.bg_token("on_accent")])
  let mark =
    checkbox_mark(
      case checked {
        True -> dot
        False -> ui.column([])
      },
      checked,
      10,
    )
  toggle(id, "radio", title, mark, checked, disabled, message)
}

pub fn switch(
  id: String,
  title: String,
  checked: Bool,
  disabled: Bool,
  change: fn(Bool) -> msg,
) -> ui.Node(msg) {
  let mark =
    row([
      ui.column([])
      |> lusx.inline([
        s.w_px(18),
        s.h_px(18),
        s.rounded_px(9),
        s.bg_token("thumb"),
        s.shadow_xs(),
      ]),
    ])
    |> lusx.inline([
      s.gap(0),
      s.w_px(38),
      s.h_px(22),
      s.padding(2, 2, 2, 2),
      s.rounded_px(12),
      s.bg_token(case checked {
        True -> "accent"
        False -> "border_strong"
      }),
      case checked {
        True -> s.end()
        False -> s.start()
      },
    ])
  toggle(id, "switch", title, mark, checked, disabled, change(!checked))
}

fn checkbox_mark(
  indicator: ui.Node(msg),
  checked: Bool,
  radius: Int,
) -> ui.Node(msg) {
  row([indicator])
  |> lusx.inline([
    s.w_px(18),
    s.h_px(18),
    s.rounded_px(radius),
    s.center(),
    case checked {
      True -> s.bg_token("accent")
      False -> s.border_px_token(1, "border_strong")
    },
  ])
}

fn toggle(
  id: String,
  role: String,
  title: String,
  mark: ui.Node(msg),
  checked: Bool,
  disabled: Bool,
  message: msg,
) -> ui.Node(msg) {
  row([
    mark,
    text(title)
      |> lusx.inline([
        s.text_token(case disabled {
          True -> "muted"
          False -> "text"
        }),
      ]),
  ])
  |> ui.on("click", fn(_) { message })
  |> control(id, role, title, disabled)
  |> ui.checked(checked)
  |> lusx.inline([
    s.start(),
    s.px(0),
    s.h_px(32),
    s.gap(2),
    s.rounded_px(8),
    s.active([s.opacity(78)]),
    s.focus_visible([s.ring_token(2, 4, "focus_ring")]),
    s.disabled([s.opacity(60)]),
  ])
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
) -> ui.Node(msg) {
  let enabled = list.filter(options, fn(item) { !item.disabled })
  let display = case
    list.find(options, fn(item) { item.value == state.value })
  {
    Ok(item) -> item.label
    Error(_) -> "请选择"
  }
  let trigger =
    row([
      text(display)
        |> lusx.inline([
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
      title <> "：" <> display,
      disabled || enabled == [],
    )
    |> ui.attr("a11y_expanded", case state.open {
      True -> "true"
      False -> "false"
    })
    |> ui.on("click", fn(_) { change(toggle_select(state)) })
    |> ui.on("expand", fn(_) { change(SelectState(..state, open: True)) })
    |> ui.on("collapse", fn(_) { change(select_state(state.value)) })
    |> ui.listen("key_down", False, fn(key) {
      let #(next, handled) = select_key(state, enabled, key)
      #(change(next), handled)
    })
    |> ui.on("blur", fn(_) { change(select_state(state.value)) })
    |> lusx.inline(action_styles(Secondary))
    |> lusx.inline([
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
          |> ui.attr("role", "option")
          |> ui.attr("tab_index", "-1")
          |> ui.selected(item.value == state.cursor)
          |> lusx.inline([s.w_percent(100), s.align_left(), selection_style()])
        }),
      )
        |> ui.attr("role", "listbox")
        |> ui.label(title)
        |> lusx.inline([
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
  |> lusx.inline([s.h_px(38), s.w_percent(100), s.overflow_visible()])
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
) -> ui.Node(msg) {
  let width = int.max(width, 44)
  let max = int.max(min, max)
  let value = int.clamp(value, min, max)
  let diameter = 16
  let travel = width - diameter
  let stop = travel * { value - min } / int.max(1, max - min)
  let from_pointer = fn(data) {
    let x = case string.split(data, ",") {
      [x, ..] ->
        case float.parse(x) {
          Ok(x) -> float.round(x)
          Error(_) ->
            case int.parse(x) {
              Ok(x) -> x
              Error(_) -> stop + diameter / 2
            }
        }
      [] -> stop + diameter / 2
    }
    let step = int.clamp(x - diameter / 2, 0, travel)
    change(min + { step * { max - min } + travel / 2 } / travel)
  }
  stack([
    row([])
      |> lusx.inline([
        s.absolute(),
        s.inset(18, 0, 18, 0),
        s.rounded_px(3),
        s.bg_token("disabled"),
      ]),
    row([])
      |> lusx.inline([
        s.absolute(),
        s.inset(18, width - stop - diameter / 2, 18, 0),
        s.rounded_px(3),
        s.bg_token("accent"),
      ]),
    row([])
      |> lusx.inline([
        s.absolute(),
        s.inset(12, width - stop - diameter, 12, stop),
        s.rounded_px(8),
        s.bg_token("panel"),
        s.border_px_token(2, "accent"),
        s.shadow_xs(),
      ]),
  ])
  |> control(id, "slider", title, disabled || min == max)
  |> ui.attr("a11y_value", int.to_string(value))
  |> ui.attr("a11y_min", int.to_string(min))
  |> ui.attr("a11y_max", int.to_string(max))
  |> ui.on("set_value", fn(raw) {
    let next = case int.parse(raw) {
      Ok(next) -> int.clamp(next, min, max)
      Error(_) -> value
    }
    change(next)
  })
  |> ui.on("click", from_pointer)
  |> ui.on("drag", from_pointer)
  |> ui.listen("key_down", False, fn(key) {
    let #(next, handled) = case key {
      "ArrowLeft" | "ArrowDown" -> #(value - 1, True)
      "ArrowRight" | "ArrowUp" -> #(value + 1, True)
      "PageDown" -> #(value - int.max(1, { max - min } / 10), True)
      "PageUp" -> #(value + int.max(1, { max - min } / 10), True)
      "Home" -> #(min, True)
      "End" -> #(max, True)
      _ -> #(value, False)
    }
    #(change(int.clamp(next, min, max)), handled)
  })
  |> lusx.inline([
    s.w_px(width),
    s.h(10),
    s.rounded_px(8),
    focus_ring(),
  ])
}

pub fn progress(title: String, value: Int) -> ui.Node(msg) {
  let percent = int.clamp(value, 0, 100)
  row([
    ui.row([])
    |> lusx.inline([
      s.w_percent(percent),
      s.h(2),
      s.bg_token("accent"),
      s.rounded_px(4),
    ]),
  ])
  |> ui.attr("role", "progressbar")
  |> ui.attr("a11y_value", int.to_string(percent))
  |> ui.attr("a11y_min", "0")
  |> ui.attr("a11y_max", "100")
  |> ui.label(title)
  |> lusx.inline([
    s.w_percent(100),
    s.h(2),
    s.gap(0),
    s.rounded_px(4),
    s.bg_token("disabled"),
  ])
}

pub fn spinner(title: String, phase: Int) -> ui.Node(msg) {
  let arc =
    canvas.path(Point(20.0, 11.0), [
      CubicTo(Point(20.0, 15.97), Point(15.97, 20.0), Point(11.0, 20.0)),
      CubicTo(Point(6.03, 20.0), Point(2.0, 15.97), Point(2.0, 11.0)),
      CubicTo(Point(2.0, 6.03), Point(6.03, 2.0), Point(11.0, 2.0)),
    ])
  ui.row([])
  |> canvas.draw(canvas.Logical, [
    canvas.stroke(
      arc,
      canvas.StrokeStyle(2.5, canvas.RoundCap, canvas.RoundJoin),
      canvas.Solid(canvas.rgb(0x238d79)),
    ),
  ])
  |> ui.attr("role", "status")
  |> ui.label(title)
  |> lusx.inline([s.w_px(22), s.h_px(22), s.rotate(phase % 8 * 45)])
}

pub fn image(source: String, description: String) -> ui.Node(msg) {
  ui.column([])
  |> ui.attr("role", "img")
  |> ui.label(description)
  |> ui.attr("image", source)
  |> lusx.inline([
    s.w_percent(100),
    s.aspect(30, 13),
    s.rounded_px(8),
    s.border_px_token(1, "border_subtle"),
  ])
}

pub fn icon(name: String, description: String) -> ui.Node(msg) {
  ui.column([])
  |> ui.attr("role", case description {
    "" -> "presentation"
    _ -> "img"
  })
  |> ui.label(description)
  |> ui.attr("image", "icon:" <> name)
  |> lusx.inline([s.w(5), s.h(5)])
}

pub fn avatar(initials: String, name: String) -> ui.Node(msg) {
  row([
    text(initials)
    |> lusx.inline([s.bold(), s.text_token("accent"), s.align_center()]),
  ])
  |> ui.attr("role", "img")
  |> ui.label(name)
  |> lusx.inline([
    s.w(11),
    s.h(11),
    s.rounded_px(22),
    s.bg_token("selected_surface"),
    s.center(),
  ])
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

pub fn badge(value: String, tone: Tone) -> ui.Node(msg) {
  let #(surface, ink, _) = tone_tokens(tone)
  ui.text(value)
  |> lusx.inline([
    s.text_px(12),
    s.weight(500),
    s.padding(2, 8, 2, 8),
    s.rounded_px(6),
    s.bg_token(surface),
    s.text_token(ink),
    s.align_center(),
  ])
}

pub fn divider() -> ui.Node(msg) {
  ui.row([])
  |> ui.attr("role", "separator")
  |> lusx.inline([s.w_percent(100), s.h_px(1), s.bg_token("border_subtle")])
}

/// A bordered section for fixed workspace columns on the same plane.
pub fn section(children: List(ui.Node(msg))) -> ui.Node(msg) {
  column(children)
  |> lusx.inline([
    s.p(5),
    s.rounded_px(12),
    s.bg_token("panel"),
    s.border_px_token(1, "border_subtle"),
  ])
}

pub fn card(children: List(ui.Node(msg))) -> ui.Node(msg) {
  section(children) |> lusx.inline([s.shadow_sm()])
}

pub fn panel(children: List(ui.Node(msg))) -> ui.Node(msg) {
  column(children)
  |> lusx.inline([
    s.p(4),
    s.rounded_px(10),
    s.bg_token("subtle"),
    s.border_px_token(1, "border_subtle"),
  ])
}

pub fn scroll_area(
  title: String,
  height: Int,
  children: List(ui.Node(msg)),
) -> ui.Node(msg) {
  column(children)
  |> ui.attr("role", "region")
  |> ui.label(title)
  |> ui.attr("tab_index", "0")
  |> lusx.inline([
    s.h_px(height),
    s.w_percent(100),
    s.scroll(),
    s.focus_visible([s.ring_inset_token(2, "focus_ring")]),
  ])
}

fn selection_style() -> s.Style {
  s.selected([
    s.bg_token("selected_surface"),
    s.text_token("selected_ink"),
    s.weight(600),
  ])
}

pub fn segmented(node: ui.Node(msg)) -> ui.Node(msg) {
  node
  |> lusx.inline([
    s.gap(1),
    s.wrap(),
    s.p(1),
    s.bg_token("sunken"),
    s.rounded_px(10),
    s.border_px_token(1, "border_subtle"),
  ])
}

pub fn segment(node: ui.Node(msg), active: Bool) -> ui.Node(msg) {
  node
  |> ui.selected(active)
  |> lusx.inline([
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
) -> ui.Node(msg) {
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
      |> ui.attr("role", "tab")
      |> ui.attr("tab_index", case item.value == selected {
        True -> "0"
        False -> "-1"
      })
      |> segment(item.value == selected)
      |> lusx.inline([s.grow()])
      |> ui.listen("key_down", False, fn(key) {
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
  |> ui.attr("role", "tablist")
  |> ui.label(title)
  |> segmented()
}

pub fn breadcrumb(
  items: List(#(String, String, msg)),
  current: String,
) -> ui.Node(msg) {
  let ancestors =
    list.flat_map(items, fn(item) {
      [link(item.0, item.1, item.2), icon("chevron_right", "")]
    })
  row(list.append(ancestors, [label(current) |> ui.selected(True)]))
  |> ui.attr("role", "navigation")
  |> ui.label("面包屑导航")
  |> lusx.inline([s.gap(1), s.wrap()])
}

pub fn sidebar(
  title: String,
  header: ui.Node(msg),
  options: List(#(String, String, value)),
  selected: value,
  change: fn(value) -> msg,
  footer: ui.Node(msg),
) -> ui.Node(msg) {
  let items =
    list.map(options, fn(item) {
      button(item.0, item.1, Quiet, False, change(item.2))
      |> ui.selected(item.2 == selected)
      |> lusx.inline([
        s.align_left(),
        s.h_px(34),
        s.w_percent(100),
        selection_style(),
      ])
    })
  column([header, column(items) |> lusx.inline([s.gap(1)]), spacer(), footer])
  |> ui.attr("role", "navigation")
  |> ui.label(title)
  |> lusx.inline([
    s.p(4),
    s.gap(6),
    s.bg_token("subtle"),
    s.border_right_token(-1, "border_subtle"),
  ])
}

pub fn alert(tone: Tone, title: String, message: String) -> ui.Node(msg) {
  let #(surface, ink, glyph) = tone_tokens(tone)
  row([
    icon(glyph, "") |> lusx.inline([s.text_token(ink)]),
    column([
      label(title) |> lusx.inline([s.text_token(ink)]),
      text(message) |> lusx.inline([s.text_wrap()]),
    ])
      |> lusx.inline([s.gap(1), s.min_w(0), s.grow()]),
  ])
  |> ui.attr("role", "alert")
  |> ui.label(title <> "。" <> message)
  |> lusx.inline([
    s.w_percent(100),
    s.p(3),
    s.rounded_px(10),
    s.start(),
    s.bg_token(surface),
  ])
}

pub opaque type TooltipState {
  TooltipState(hovered: Bool, focused: Bool, dismissed: Bool)
}

pub fn tooltip_state() -> TooltipState {
  TooltipState(False, False, False)
}

pub fn tooltip(
  trigger: ui.Node(msg),
  value: String,
  state: TooltipState,
  change: fn(TooltipState) -> msg,
) -> ui.Node(msg) {
  let visible = !state.dismissed && { state.hovered || state.focused }
  let trigger =
    trigger
    |> ui.on("pointer_enter", fn(_) {
      change(TooltipState(..state, hovered: True, dismissed: False))
    })
    |> ui.on("pointer_leave", fn(_) {
      change(TooltipState(..state, hovered: False))
    })
    |> ui.on("focus", fn(_) {
      change(TooltipState(..state, focused: True, dismissed: False))
    })
    |> ui.on("blur", fn(_) { change(TooltipState(..state, focused: False)) })
    |> ui.listen("key_down", False, fn(key) {
      case key {
        "Escape" if visible -> #(
          change(TooltipState(..state, dismissed: True)),
          True,
        )
        _ -> #(change(state), False)
      }
    })
  let children = case visible {
    True -> [
      trigger,
      text(value)
        |> ui.attr("role", "tooltip")
        |> ui.label(value)
        |> lusx.inline([
          s.absolute(),
          s.left(0),
          s.top(42),
          s.nowrap(),
          s.text_token("text"),
          s.bg_token("elevated"),
          s.shadow_md(),
          s.shadow_md_contact(),
          s.border_px_token(1, "border_subtle"),
          s.text_px(13),
          s.px(3),
          s.py(2),
          s.rounded_px(8),
        ]),
    ]
    False -> [trigger]
  }
  stack(children) |> lusx.inline([s.overflow_visible(), s.items_start()])
}

pub fn toast(
  tone: Tone,
  title: String,
  message: String,
  dismiss_id: String,
  dismiss: msg,
) -> ui.Node(msg) {
  let #(surface, ink, glyph) = tone_tokens(tone)
  row([
    icon(glyph, "") |> lusx.inline([s.text_token(ink)]),
    column([
      label(title) |> lusx.inline([s.text_token(ink)]),
      text(message) |> lusx.inline([s.text_wrap()]),
    ])
      |> lusx.inline([s.gap(1), s.grow(), s.min_w(0)]),
    icon_button(dismiss_id, "close", "关闭通知", False, dismiss),
  ])
  |> ui.attr("role", "status")
  |> ui.label(title <> "。" <> message)
  |> lusx.inline([
    s.p(3),
    s.rounded_px(12),
    s.bg_token(surface),
    s.border_px_token(1, "border_subtle"),
    s.shadow_md(),
    s.shadow_md_contact(),
  ])
}
