import glui
import glui/effect
import glui/style
import glui/subscription as sub

pub const permissions = [
  "host",
  "host:bytes",
  "host:ordered",
  "host:latest",
  "host:lossy",
  "host:pixels",
  "host:grid",
]

pub type Msg {
  Echo(Result(BitArray, effect.Error))
  Ordered(sub.HostEvent)
  Latest(sub.HostEvent)
  Lossy(sub.HostEvent)
  Grid(sub.HostEvent)
  Cancel
  Shortcut
  Leaked
  MoveFocus
}

pub type Model {
  Model(
    echoed: Bool,
    ordered: String,
    latest: String,
    lossy: String,
    live: Bool,
    grid: String,
  )
}

pub fn init() {
  #(
    Model(False, "", "", "", True, ""),
    effect.host_bytes("bytes", "echo", <<0, 255>>, Echo),
  )
}

pub fn subscriptions(m: Model) {
  case m.live {
    False -> sub.none()
    True ->
      sub.batch([
        sub.host("a", "ordered", <<1, 2, 3>>, Ordered),
        sub.host("b", "latest", <<1, 2, 3>>, Latest),
        sub.host("c", "lossy", <<1, 2, 3>>, Lossy),
        sub.host("panel", "surface:grid", <<>>, Grid),
      ])
  }
}

fn event(e: sub.HostEvent) {
  case e {
    sub.Ready -> "R"
    sub.Data(<<1>>) -> "1"
    sub.Data(<<2>>) -> "2"
    sub.Data(<<3>>) -> "3"
    sub.Gap(2) -> "G"
    sub.End -> "E"
    _ -> "!"
  }
}

pub fn update(m: Model, msg: Msg) {
  let next = case msg {
    Echo(result) -> Model(..m, echoed: result == Ok(<<0, 255>>))
    Ordered(e) -> Model(..m, ordered: m.ordered <> event(e))
    Latest(e) -> Model(..m, latest: m.latest <> event(e))
    Lossy(e) -> Model(..m, lossy: m.lossy <> event(e))
    Grid(e) -> Model(..m, grid: m.grid <> event(e))
    Cancel -> Model(..m, live: False)
    Shortcut -> Model(..m, grid: m.grid <> "T")
    Leaked -> Model(..m, grid: "leaked")
    MoveFocus -> m
  }
  let command = case msg {
    MoveFocus -> effect.focus("cancel")
    _ -> effect.none()
  }
  #(next, command)
}

pub fn view(m: Model) {
  glui.column([
    glui.text(case m.echoed {
      True -> "echoed"
      False -> "pending"
    }),
    glui.text(m.ordered <> "/" <> m.latest <> "/" <> m.lossy),
    glui.text("grid:" <> m.grid),
    glui.surface("pixels", "animation", <<>>)
    |> glui.style([style.Width(80), style.Height(32)]),
    glui.Surface("grid", "panel", <<>>)
    |> glui.id("grid")
    |> glui.style([style.Width(80), style.Height(32)]),
    glui.button("cancel") |> glui.id("cancel") |> glui.on_click(Cancel),
    glui.text(case m.live {
      True -> "active"
      False -> "cancelled"
    }),
  ])
  |> glui.listen("key_down:Ctrl+Shift+t", True, fn(_) { #(Shortcut, True) })
  |> glui.listen("key_down:f", True, fn(_) { #(MoveFocus, False) })
  |> glui.listen_keys(["Ctrl+c"], fn(_) { #(Leaked, True) })
}
