import gleam/int
import glui
import glui/style as s

pub type Model {
  Model(rows: List(Int), clicked: Bool)
}

pub type Msg {
  Show(List(Int))
  Select
}

pub fn init() {
  Model([1, 2], False)
}

pub fn update(m: Model, msg: Msg) {
  case msg {
    Show(rows) -> Model(..m, rows: rows)
    Select -> Model(..m, clicked: True)
  }
}

fn color(i, reason) {
  case i {
    0 -> panic as reason
    _ -> i * 0x112233
  }
}

fn row(i, select) {
  let #(bg, ink) = case i {
    1 -> #(0x123456, 0xffffff)
    _ -> #(0xabcdef, 0)
  }
  glui.row([
    glui.text("avatar")
      |> glui.style([
        s.w_px(28),
        s.bg(color(i, "avatar")),
        s.rounded_px(14),
        s.text_color(color(i, "later")),
      ]),
    glui.text(int.to_string(i))
      |> glui.style([
        s.px(2),
        s.bg(bg),
        s.text_color(ink),
        s.weight(600),
        s.bg(color(i, "pill")),
        s.text_px(12),
      ]),
    glui.row([])
      |> glui.style([s.w_percent(i * 25), s.h_px(6), s.bg(0x2563eb)]),
  ])
  |> glui.on("click", fn(_) { select })
}

pub fn view(m: Model) {
  glui.column([
    glui.button("move") |> glui.on_click(Show([2, 1])),
    glui.button("fail") |> glui.on_click(Show([0])),
    glui.button("hide") |> glui.on_click(Show([])),
    glui.button("restore") |> glui.on_click(Show([1, 2])),
    glui.keyed_list(items: m.rows, key: fn(i) { i }, render: fn(i) {
      row(i, Select)
    }),
  ])
}
