import glui

pub type Model {
  Model(name: String, open: Bool, extra: Bool)
}

pub fn init() {
  Model("first", True, False)
}

pub fn update(m: Model, msg: String) {
  case msg {
    "toggle" -> Model(..m, open: !m.open)
    "extra" -> Model(..m, extra: !m.extra)
    name -> Model(..m, name: name)
  }
}

pub fn view(m: Model) {
  glui.column([
    {
      let body = case m.open {
        True -> {
          let label = "old:" <> m.name
          glui.row([
            glui.text(label),
            glui.text(label),
            ..case m.extra {
              True -> [glui.text("extra row"), glui.text(m.name)]
              False -> []
            }
          ])
        }
        False -> glui.text("closed")
      }
      body |> glui.id(m.name)
    },
    glui.row([
      glui.button("rename") |> glui.on_click("second") |> glui.id("rename"),
      glui.button("toggle") |> glui.on_click("toggle"),
      glui.button("extra") |> glui.on_click("extra"),
    ]),
  ])
}
