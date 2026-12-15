import gleam/int
import gleam/list
import glui
import glui/subscription

pub type Model {
  Model(
    angle: Int,
    menu: Bool,
    hidden: Int,
    query: String,
    window: Int,
    rows: List(Int),
  )
}

pub type Msg {
  Frame
  ToggleMenu
  Filter
  Search
  ScrollSameFirst
  ScrollNextFirst
}

pub fn init() {
  Model(0, False, 0, "", 0, [1, 2, 3, 4])
}

pub fn subscriptions(_: Model) {
  subscription.every(6, fn(_) { Frame })
}

pub fn update(m: Model, msg: Msg) {
  case msg {
    Frame -> Model(..m, angle: m.angle + 6)
    ToggleMenu -> Model(..m, menu: !m.menu)
    Filter -> Model(..m, hidden: 2 - m.hidden)
    Search -> Model(..m, query: m.query <> "x")
    ScrollSameFirst -> Model(..m, window: m.window + 1)
    ScrollNextFirst -> Model(..m, window: m.window + 10)
  }
}

fn overlay(menu) {
  case menu {
    True -> [glui.text("menu")]
    False -> []
  }
}

fn allows(hidden, i) {
  i != hidden
}

fn table(m: Model) {
  let rows = list.filter(m.rows, fn(i) { allows(m.hidden, i) })
  glui.keyed_list(items: rows, key: fn(i) { i }, render: fn(i) {
    glui.text("row:" <> int.to_string(i))
  })
}

fn visible(window) {
  #(window / 10, window % 10)
}

fn virtual_list(m: Model) {
  let #(first, _) = visible(m.window)
  let suffix = list.drop(m.rows, first)
  glui.keyed_list(items: list.take(suffix, 2), key: fn(i) { i }, render: fn(i) {
    glui.text("item:" <> int.to_string(i))
  })
}

pub fn view(m: Model) {
  let spinner = [glui.text("angle:" <> int.to_string(m.angle))]
  glui.column([
    glui.row([
      glui.column([glui.text("sidebar"), table(m)]),
      glui.column([
        glui.row([glui.text("toolbar"), ..spinner]),
        glui.text("search:" <> m.query),
        virtual_list(m),
      ]),
    ]),
    glui.button("Frame") |> glui.on_click(Frame),
    glui.button("ToggleMenu") |> glui.on_click(ToggleMenu),
    glui.button("Filter") |> glui.on_click(Filter),
    glui.button("Search") |> glui.on_click(Search),
    glui.button("ScrollSameFirst") |> glui.on_click(ScrollSameFirst),
    glui.button("ScrollNextFirst") |> glui.on_click(ScrollNextFirst),
    ..overlay(m.menu)
  ])
  |> glui.attr("decorations", "false")
}
