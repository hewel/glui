import gleam/int
import ibex_blitz
import lui/component
import lui/html
import lui/step
import lui/view.{type Node}

pub type Model {
  Model(count: Int)
}

pub type Msg {
  Increment
}

const button_styles = [
  #("margin", "24px"),
  #("min-width", "144px"),
  #("padding", "12px 20px"),
  #("border", "1px solid #164e63"),
  #("border-radius", "6px"),
  #("background", "#155e75"),
  #("color", "white"),
  #("font", "600 18px sans-serif"),
  #("font-variant-numeric", "tabular-nums"),
]

pub fn update(model: Model, msg: Msg) -> Model {
  case msg {
    Increment -> Model(count: model.count + 1)
  }
}

pub fn view(model: Model) -> Node(Msg) {
  html.button([html.text("Count: " <> int.to_string(model.count))])
  |> html.attr("id", "increment")
  |> html.attr("type", "button")
  |> html.styles(button_styles)
  |> html.on_click(Increment)
}

pub fn main() -> Nil {
  let counter =
    component.simple(
      "Counter",
      fn() { step.stay(Model(count: 0)) },
      fn(model, msg) { step.stay(update(model, msg)) },
      fn(_ctx, model) { view(model) },
    )
  ibex_blitz.start(counter, Nil)
}
