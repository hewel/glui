import gleam/int
import glui

pub type Record {
  Record(id: String, value: String)
}

pub type Model {
  Model(left: Record, right: Record, result: String, fault: String)
}

pub type Msg {
  Fail(String)
  Replace
  Select(String)
  Edit(String, String)
  Submit(String)
}

pub fn init() {
  Model(Record("A", "Select"), Record("B", "Select"), "ready", "")
}

pub fn update(m: Model, msg: Msg) {
  case msg {
    Fail(fault) -> Model(..m, fault: fault, result: "must not publish")
    Replace -> Model(..m, left: Record(..m.left, id: "C"))
    Select(id) -> Model(..m, result: "click:" <> id)
    Submit(id) -> Model(..m, result: "submit:" <> id)
    Edit(id, value) -> {
      let result = "input:" <> id <> ":" <> value
      case id == m.left.id {
        True -> Model(..m, left: Record(id, value), result: result)
        False -> Model(..m, right: Record(id, value), result: result)
      }
    }
  }
}

fn change(fault: String, id: String) {
  case fault {
    "both" -> panic as "change failed"
    _ -> fn(value) { Edit(id, value) }
  }
}

fn submit(fault: String, id: String) {
  case fault {
    "both" | "submit" -> panic as "submit failed"
    _ -> Submit(id)
  }
}

fn trap() -> Bool {
  panic as "unexpected evaluation"
}

fn checked(fault: String) {
  case fault {
    "order" -> panic as "later slot"
    "overflow" -> int.to_string(4_000_000_000 * 4_000_000_000)
    "assert" -> {
      let assert True = fault == ""
      "missed assert"
    }
    "unused" -> {
      let _unused = trap()
      "missed let"
    }
    _ ->
      case fault != "" && trap(), fault == "" || trap() {
        False, True -> "safe"
        _, _ -> panic as "unchosen case"
      }
  }
}

fn action(label, msg) {
  glui.button(label) |> glui.on_click(msg)
}

pub fn view(m: Model) -> glui.Node(Msg) {
  let Model(result:, fault:, ..) = m
  let header = glui.text(result)
  glui.column([
    header,
    action("Select", Select(m.left.id)),
    action("Select", Select(m.right.id)),
    glui.input(
      m.left.value,
      placeholder: "",
      on_change: change(m.fault, m.left.id),
      submit: submit(m.fault, m.left.id),
    ),
    glui.input(
      m.right.value,
      placeholder: "",
      on_change: fn(value) { Edit(m.right.id, value) },
      submit: Submit(m.right.id),
    ),
    case fault {
      "order" -> action("invalid", Replace) |> glui.on_click(Replace)
      _ -> glui.text("valid")
    },
    glui.text(checked(fault)),
    glui.button("replace") |> glui.on_click(Replace),
    glui.button("both") |> glui.on_click(Fail("both")),
    glui.button("submit") |> glui.on_click(Fail("submit")),
    glui.button("overflow") |> glui.on_click(Fail("overflow")),
    glui.button("assert") |> glui.on_click(Fail("assert")),
    glui.button("unused") |> glui.on_click(Fail("unused")),
    glui.button("order") |> glui.on_click(Fail("order")),
  ])
}
