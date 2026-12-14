import glui

pub type Model {
  Model(keys: List(String), draft: String, log: String)
}

pub type Msg {
  Rows(List(String))
  Edit(String)
  Log(String)
}

pub fn init() {
  Model(["a", "b"], "", "events:")
}

pub fn update(m: Model, msg: Msg) {
  case msg {
    Rows(keys) -> Model(..m, keys: keys)
    Edit(value) -> Model(..m, draft: value)
    Log(value) -> Model(..m, log: m.log <> value)
  }
}

fn row(key: String, draft: String) {
  case key {
    "b" ->
      glui.input(draft, placeholder: "", on_change: Edit, submit: Log("submit"))
      |> glui.id("editor")
    _ -> glui.text(key)
  }
}

fn events() {
  glui.column([
    glui.button("go")
      |> glui.on_click("D")
      |> glui.on("click", fn(_) { "T" })
      |> glui.id("go"),
    glui.button("stop")
      |> glui.on_click("unexpected")
      |> glui.listen("click", False, fn(_) { #("S", True) })
      |> glui.id("stop"),
  ])
  |> glui.listen("click", True, fn(_) { #("C", False) })
  |> glui.on("click", fn(_) { "B" })
  |> glui.map(Log)
}

pub fn view(m: Model) -> glui.Node(Msg) {
  glui.column([
    glui.text(m.log),
    glui.button("insert") |> glui.on_click(Rows(["c", "a", "b"])),
    glui.button("move") |> glui.on_click(Rows(["b", "c", "a"])),
    glui.button("delete") |> glui.on_click(Rows(["b", "a"])),
    glui.keyed_list_by(items: m.keys, key: fn(k) { k }, render: fn(k) {
      row(k, m.draft)
    }),
    events(),
  ])
}
