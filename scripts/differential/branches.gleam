import glui

pub type Choice {
  Some(String, String)
  Other(String, String)
  None
}

pub type Model {
  Model(
    choice: Choice,
    enabled: Bool,
    suffix: String,
    nested: Bool,
    fault: String,
  )
}

pub fn init() {
  Model(Some("first", ":"), True, "safe", True, "")
}

pub fn update(m: Model, msg: String) {
  case msg {
    "change" -> Model(..m, choice: Some("second", ":"))
    "other" -> Model(..m, choice: Other("!", "third"))
    "guard" -> Model(..m, enabled: False, suffix: "trap")
    "leave" -> Model(None, True, "trap", False, "")
    "return" -> init()
    "nested" -> Model(..m, nested: False)
    _ -> Model(..m, fault: msg)
  }
}

fn first(choice, fault) {
  case fault {
    "both" -> panic as "first subject"
    _ -> choice
  }
}

fn second(enabled, fault) {
  case fault {
    "both" | "second" -> panic as "second subject"
    _ -> enabled
  }
}

fn checked(value) {
  case value {
    "trap" -> panic as "inactive derived"
    _ -> value
  }
}

pub fn view(m: Model) {
  let x = "outer"
  glui.column([
    case first(m.choice, m.fault), second(m.enabled, m.fault) {
      Some(x, sep), ok | Other(sep, x), ok if ok -> {
        let shared = x <> sep <> checked(m.suffix)
        glui.row([
          glui.text(shared),
          glui.text(shared),
          case m.nested {
            True -> {
              let x = x <> " nested"
              glui.text(x)
            }
            False -> glui.text(panic as "nested failure")
          },
        ])
      }
      None, _ ->
        glui.input(
          x,
          placeholder: m.suffix,
          on_change: fn(s) { s },
          submit: "return",
        )
      _, _ -> glui.text(x)
    },
    glui.text(x),
    glui.button("change") |> glui.on_click("change"),
    glui.button("other") |> glui.on_click("other"),
    glui.button("guard") |> glui.on_click("guard"),
    glui.button("leave") |> glui.on_click("leave"),
    glui.button("return") |> glui.on_click("return"),
    glui.button("nested") |> glui.on_click("nested"),
    glui.button("both") |> glui.on_click("both"),
    glui.button("second") |> glui.on_click("second"),
  ])
}
