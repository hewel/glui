import lusx
import lusx/style as s
import ui
import ui/components/primitives.{control, icon, row, text}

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
