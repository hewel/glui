import glui
import glui/motion as m
import glui/style as s

pub const window = #("Glui · Listening notes", 380, 360)

pub type Model {
  Model(cover: Bool, notes: Bool)
}

pub type Msg {
  ToggleCover
  ToggleNotes
}

pub fn init() -> Model {
  Model(False, False)
}

pub fn update(model: Model, message: Msg) -> Model {
  case message {
    ToggleCover -> Model(..model, cover: !model.cover)
    ToggleNotes -> Model(..model, notes: !model.notes)
  }
}

fn toggle(id: String, label: String, message: Msg) -> glui.Node(Msg) {
  glui.button(label)
  |> glui.id(id)
  |> glui.on_click(message)
  |> glui.style([
    s.h_px(44),
    s.bg(0x193142),
    s.text_color(0xFFFFFF),
    s.rounded_px(8),
  ])
}

pub fn view(model: Model) -> glui.Node(Msg) {
  let timing = m.Tween(240, m.EaseInOut)
  glui.column([
    toggle("cover", "Toggle track preview", ToggleCover),
    glui.row([glui.text("01   Morning tide") |> glui.style([s.bold()])])
      |> glui.style([
        s.h_px(64),
        s.bg(0xBCE8DE),
        s.rounded_px(8),
        s.reveal(open: model.cover, axis: s.Horizontal, over: timing),
      ]),
    toggle("notes", "Toggle recording notes", ToggleNotes),
    glui.column([
      glui.text("Recorded at dawn on the north pier."),
      glui.text("Listen for the ferry in the final bars."),
    ])
      |> glui.style([s.gap(1), s.collapse(open: model.notes, over: timing)]),
    glui.text("Up next: Open water") |> glui.style([s.bold()]),
  ])
  |> glui.style([
    s.start(),
    s.stretch(),
    s.p(6),
    s.gap(3),
    s.bg(0xFAFAF7),
    s.text_color(0x193142),
  ])
}
