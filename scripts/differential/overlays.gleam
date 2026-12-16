import glui
import glui/components as c
import glui/headless/disclosure
import glui/headless/select
import glui/i18n
import glui/style as s

pub fn init() {
  "initial"
}

pub fn update(_, message) {
  message
}

pub fn view(model: String) {
  let choices = [c.Choice("a", 1, "One", False), c.Choice("b", 2, "Two", False)]
  let state = select.open(c.select_state(1), [1, 2])
  let tip = disclosure.tooltip(c.tooltip_state(), disclosure.Focus(True))
  let card =
    c.column([
      c.select(i18n.default(), "pick", "Number", choices, state, False, fn(_) {
        model
      }),
      c.tooltip(
        c.button("hint", "Help", c.Quiet, False, model),
        "Hint",
        tip,
        fn(_) { model },
      ),
      c.box([]) |> glui.style([s.h_px(300)]),
    ])
    |> glui.id("card")
    |> glui.on("pointer_down", fn(data) { data })
    |> glui.style([s.scroll(), s.opacity(60), s.gap(0), s.w_px(180), s.h_px(80)])
  c.stack([
    c.column([card])
    |> glui.style([
      s.absolute(),
      s.left(20),
      s.top(150),
      s.w_px(180),
      s.h_px(80),
      s.clip(),
    ])
    |> glui.modal(True),
  ])
}
