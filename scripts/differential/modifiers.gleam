import glui
import glui/style

pub type Model {
  Model(dark: Bool, value: String, log: String, live: String)
}

pub type Msg {
  Toggle
  Edit(String)
  Record(String)
  Invalid
}

pub fn init() {
  Model(False, "initial", "", "polite")
}

pub fn update(m: Model, msg: Msg) {
  case msg {
    Toggle -> Model(..m, dark: !m.dark, log: "")
    Edit(value) -> Model(..m, value: value)
    Record(event) -> Model(..m, log: m.log <> event)
    Invalid -> Model(..m, live: "bad", value: "must not publish")
  }
}

fn key(dark) {
  case dark {
    True -> "selected"
    False -> "disabled"
  }
}

fn make_handler(dark) {
  fn(_) { Record(key(dark)) }
}

pub fn view(m: Model) {
  glui.column([
    glui.text("outer") |> glui.attr("label", "inner") |> glui.label(m.value),
    glui.text("inner")
      |> glui.label(m.value)
      |> glui.label("middle")
      |> glui.label("last")
      |> glui.attr("a11y_live", m.live)
      |> glui.attr("a11y_live", "off"),
    glui.text("flag") |> glui.attr(key(m.dark), "true"),
    glui.column([
      glui.input(m.value, placeholder: "edit", on_change: Edit, submit: Toggle),
    ])
      |> glui.style([style.Gap(3), style.opacity(90)])
      |> glui.style(case m.dark {
        True -> [style.Gap(7), style.opacity(50)]
        False -> []
      })
      |> glui.style([style.opacity(80)]),
    glui.row([
      glui.button("target")
      |> glui.listen("click", True, fn(_) { #(Record("C"), False) })
      |> glui.id("target")
      |> glui.listen("click", False, fn(_) { #(Record(key(m.dark)), m.dark) })
      |> glui.listen("click", False, fn(_) { #(Record("B"), False) })
      |> glui.listen("pointer_down", False, fn(data) {
        #(Record(data <> key(m.dark)), False)
      }),
    ])
      |> glui.listen("click", True, fn(_) { #(Record("<"), False) })
      |> glui.listen("click", False, fn(_) { #(Record(">"), False) })
      |> glui.listen("pointer_down", True, fn(_) { #(Record("P"), False) }),
    glui.text("log:" <> m.log),
    glui.button("toggle") |> glui.on_click(Toggle),
    glui.button("invalid") |> glui.on_click(Invalid),
    glui.button("disabled") |> glui.disabled(True),
    glui.button("snapshot")
      |> glui.listen("click", True, fn(_) { #(Toggle, False) })
      |> glui.on("click", make_handler(m.dark)),
    glui.text(case m.value {
      "" -> ""
      _ -> "abc"
    })
      |> glui.attr("spans", "v1;3"),
    glui.button("short") |> glui.on_click(Edit("")),
  ])
}
