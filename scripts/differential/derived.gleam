import gleam/int
import gleam/list
import glui

pub type Model {
  Model(window: Int, rows: List(Int), price: Int, quantity: Int, flag: Bool)
}

pub type Msg {
  Nudge
  Scroll
  Replace
  Buy
  Fail
}

pub fn init() {
  Model(0, [1, 2, 3], 7, 2, True)
}

pub fn update(m: Model, msg: Msg) {
  case msg {
    Nudge -> Model(..m, window: m.window + 1)
    Scroll -> Model(..m, window: m.window + 10)
    Replace -> Model(..m, rows: [4, 5, 6])
    Buy -> Model(..m, quantity: m.quantity + 1)
    Fail -> Model(..m, flag: False)
  }
}

fn visible(window) {
  #(window / 10, window % 10)
}

fn pair(x) {
  #(x, x + 1)
}

fn prices(m: Model) {
  let total = m.price * m.quantity
  glui.row([
    glui.text("left:" <> int.to_string(total)),
    glui.text("right:" <> int.to_string(total)),
  ])
}

pub fn view(m: Model) {
  let #(first, _) = visible(m.window)
  let suffix = list.drop(m.rows, first)
  glui.column([
    glui.text(case suffix {
      [x, ..] -> int.to_string(x)
      [] -> "empty"
    }),
    prices(m),
    {
      let #(a, b) = pair(m.window)
      glui.row([glui.text(int.to_string(a)), glui.text(int.to_string(b))])
    },
    {
      let label = case m.flag {
        True -> "safe"
        False -> panic as "chosen failure"
      }
      glui.text(label)
    },
    glui.button("nudge") |> glui.on_click(Nudge),
    glui.button("scroll") |> glui.on_click(Scroll),
    glui.button("replace") |> glui.on_click(Replace),
    glui.button("buy") |> glui.on_click(Buy),
    glui.button("fail") |> glui.on_click(Fail),
  ])
}
