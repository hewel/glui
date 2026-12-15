import glui
import glui/style as s

pub type Model {
  Model(mode: String, id: String, value: String, outer: String, fault: String)
}

pub type Msg {
  Mode(String)
  Rename
  Edit(String)
  Outer(String)
  Fail(String)
}

pub fn init() {
  Model("compiled", "a", "initial", "first", "")
}

pub fn update(m: Model, msg: Msg) {
  case msg {
    Mode(mode) -> Model(..m, mode: mode)
    Rename -> Model(..m, id: "b")
    Edit(value) -> Model(..m, value: value)
    Outer(label) -> Model(..m, outer: label)
    Fail(fault) -> Model(..m, fault: fault)
  }
}

fn opaque_button(fault: String) -> glui.Node(Msg) {
  let assert False = fault == "unreachable"
  glui.button(case fault {
    "both" -> panic as "arm first"
    _ -> "target"
  })
  |> glui.style([s.Gap(1)])
  |> glui.label("inner")
  |> glui.style([s.Gap(2)])
}

pub fn view(m: Model) {
  glui.column([
    case m.mode {
      "compiled" ->
        glui.column([
          glui.input(m.value, placeholder: "", on_change: Edit, submit: Rename),
          glui.text("space") |> glui.style([s.h_px(240)]),
        ])
        |> glui.id(m.value)
      "opaque" ->
        glui.column([
          glui.input(
            m.value,
            placeholder: m.outer,
            on_change: Edit,
            submit: Rename,
          ),
          glui.text("space") |> glui.style([s.h_px(240)]),
        ])
        |> glui.id("other")
      _ -> glui.row([])
    }
      |> glui.id(m.id)
      |> glui.style([s.h_px(60), s.scroll()]),
    glui.row([
      case m.mode {
        "compiled" -> glui.button("target")
        _ -> opaque_button(m.fault)
      }
      |> glui.label(m.outer)
      |> glui.style([s.Gap(3)])
      |> glui.style(case m.outer {
        "first" -> []
        _ -> [s.Gap(4)]
      })
      |> glui.id(case m.fault {
        "" -> "target"
        _ -> panic as "outer last"
      })
      |> glui.listen("click", False, fn(_) { #(Outer(m.outer <> "!"), False) }),
    ]),
    glui.button("compiled") |> glui.on_click(Mode("compiled")),
    glui.button("opaque") |> glui.on_click(Mode("opaque")),
    glui.button("other") |> glui.on_click(Mode("other")),
    glui.button("rename") |> glui.on_click(Rename),
    glui.button("both") |> glui.on_click(Fail("both")),
    glui.button("outer") |> glui.on_click(Fail("outer")),
  ])
}
