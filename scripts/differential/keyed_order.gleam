import gleam/int
import glui
import glui/style
import glui/subscription

pub type Model {
  Model(fault: String, count: Int, draft: String)
}

pub fn init() {
  Model("", 0, "before")
}

pub fn update(m: Model, msg: String) {
  case msg {
    "count" -> Model(..m, count: m.count + 1)
    "edit" -> Model(..m, draft: "after")
    fault -> Model(..m, fault: fault)
  }
}

pub fn subscriptions(m: Model) -> subscription.Subscription(String) {
  case m.fault {
    "sub" -> panic as "subscription"
    _ -> subscription.none()
  }
}

fn items(fault) {
  case fault {
    "items" -> panic as "items first"
    _ -> [1, 2]
  }
}

fn keys(fault) {
  case fault {
    "items" | "factory" -> panic as "key factory"
    _ -> fn(i) {
      case fault, i {
        "key", 2 -> panic as "later key"
        "first", _ | "sub", _ | "second", _ -> -1
        _, _ -> 0 - i
      }
    }
  }
}

fn label(i, fault, draft, suffix) {
  case fault, i {
    "key", 1 | "first", 1 | "style", 1 -> panic as "first row"
    "second", 2 -> panic as "second row"
    _, _ -> glui.text(draft <> int.to_string(i) <> suffix)
  }
}

fn named(s) {
  glui.text("named:" <> s)
}

fn fail(name) {
  glui.button(name) |> glui.on_click(name)
}

pub fn view(m: Model) {
  let suffix = case m.count < 2 {
    True -> "!"
    False -> "?"
  }
  glui.column([
    glui.keyed_list(items(m.fault), keys(m.fault), fn(i) {
      label(i, m.fault, m.draft, suffix)
    })
      |> glui.style(case m.fault {
        "style" -> panic as "outer style"
        _ -> [style.Gap(2)]
      })
      |> glui.id(m.draft),
    glui.column([
      glui.keyed_list_by(["a"], fn(s) { s <> "!" }, named)
      |> glui.style([style.Gap(1)])
      |> glui.id(m.draft <> "-named"),
    ]),
    fail("count"),
    fail("edit"),
    fail("items"),
    fail("factory"),
    fail("key"),
    fail("first"),
    fail("style"),
    fail("sub"),
    fail("second"),
  ])
}
