import gleam/int
import gleam/io
import gleam/list
import gleam/result
import gleam/string
import glui
import glui/style as s
import glui_shadcn/theme

const header = 0x1d

pub opaque type Packet(a) {
  Packet(value: a, name: String)
}

fn open(frame: BitArray) -> Result(Packet(Int), Nil) {
  case frame {
    <<tag:5, 3:3, value:little-signed-size(16), "ok":utf8, tail:bytes>>
      if tag == header && value < 0
    ->
      case tail {
        <<>> -> Ok(Packet(value, "frame:valid"))
        _ -> Error(Nil)
      }
    _ -> Error(Nil)
  }
}

fn decode(frame: BitArray) -> Result(String, Nil) {
  use packet <- result.try(open(frame))
  case packet {
    Packet(n, "frame:" <> status) if n % 2 == -1 ->
      Ok(status <> ":" <> int.to_string(n))
    _ -> Error(Nil)
  }
}

fn sum(n: Int, acc: Int) -> Int {
  case n {
    0 -> acc
    _ -> sum(n - 1, acc + n)
  }
}

fn inspect_pair(item: #(Int, List(String))) -> String {
  case item {
    #(0, [first, ..]) | #(1, [_, first, ..]) -> first
    _ -> "missing"
  }
}

fn report() -> String {
  let n = -123
  let frame = <<header:5, 3:3, n:little-size(16), "ok":utf8>>
  let assert Ok(decoded) = decode(frame)
  let assert Error(Nil) = decode(<<1:1>>)
  let picked = list.map([#(0, ["x"]), #(1, ["y", "z"])], inspect_pair)
  let suffix = case <<1.25:float-size(32)>> {
    <<x:float-size(32)>> if x >. 1.0 -> "float"
    _ -> "mismatch"
  }
  string.join(
    [decoded, string.concat(picked), int.to_string(sum(1000, 0)), suffix],
    " / ",
  )
}

pub fn main() {
  io.println(report())
}

pub fn init() -> String {
  report()
}

pub fn update(model: String, _: Nil) -> String {
  model
}

fn with_value(value: a, render: fn(a) -> b) -> b {
  render(value)
}

pub fn view(model: String) -> glui.Node(Nil) {
  use message <- with_value(model)
  glui.column([
    glui.text(message)
    |> glui.attr("font", "monospace")
    |> glui.style([
      s.text_px(15),
      s.weight(500),
      s.tabular_nums(),
      s.text_token("text"),
      s.px(5),
      s.py(3),
      s.rounded_px(8),
      s.corners_continuous(),
      s.bg_token("sunken"),
      s.border_rgba(1, 255, 255, 255, 28),
    ]),
  ])
  |> glui.style([
    s.w_percent(100),
    s.h_percent(100),
    s.p(6),
    s.center(),
    s.items_center(),
    theme.dark(),
    s.bg_token("surface"),
    ..theme.apply_palette(theme.neutral_dark())
  ])
}
