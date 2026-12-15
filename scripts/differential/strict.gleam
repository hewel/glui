import gleam/int
import glui
import glui/style

pub type Model {
  Model(price: Int, quantity: Int, name: String, fault: String)
}

pub type Msg {
  Rename
  Buy
  Fail(String)
}

pub fn init() {
  Model(7, 2, "before", "")
}

pub fn update(m: Model, msg: Msg) {
  case msg {
    Rename -> Model(..m, name: "after")
    Buy -> Model(..m, quantity: m.quantity + 1)
    Fail(reason) -> Model(..m, quantity: 0, name: "lost", fault: reason)
  }
}

fn checked(fault, trigger, reason) -> String {
  case fault == trigger {
    True -> panic as reason
    False -> "safe"
  }
}

fn reverse(first, second) {
  glui.row([glui.text(second), glui.text(first)])
}

pub fn view(m: Model) {
  let total = m.price * m.quantity
  let _unused = checked(m.fault, "unused", "unused let")
  glui.column([
    glui.text(m.name),
    glui.text("left:" <> int.to_string(total)),
    glui.text("right:" <> int.to_string(total)),
    glui.column([glui.text(checked(m.fault, "both", "child panic"))])
      |> glui.style(case m.fault {
        "both" | "parent" -> panic as "parent style"
        _ -> [style.Gap(2)]
      }),
    reverse(
      checked(m.fault, "args", "first argument"),
      checked(m.fault, "args", "second argument"),
    ),
    glui.button("rename") |> glui.on_click(Rename),
    glui.button("buy") |> glui.on_click(Buy),
    glui.button("unused") |> glui.on_click(Fail("unused")),
    glui.button("both") |> glui.on_click(Fail("both")),
    glui.button("parent") |> glui.on_click(Fail("parent")),
    glui.button("args") |> glui.on_click(Fail("args")),
  ])
}
