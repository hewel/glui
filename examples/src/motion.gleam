import glui
import glui/motion as m
import glui/style as s
import glui_shadcn/button
import glui_shadcn/switch
import glui_shadcn/theme
import glui_shadcn/tokens as t

pub const window = #("Glui · Motion", 420, 300)

pub type Model {
  Model(checked: Bool, visible: Bool)
}

pub type Msg {
  SetChecked(Bool)
  ToggleBox
}

pub fn init() -> Model {
  Model(False, True)
}

pub fn update(model: Model, message: Msg) -> Model {
  case message {
    SetChecked(checked) -> Model(..model, checked: checked)
    ToggleBox -> Model(..model, visible: !model.visible)
  }
}

pub fn view(model: Model) -> glui.Node(Msg) {
  let opacity = case model.visible {
    True -> 100
    False -> 0
  }
  let config =
    button.Config(
      "fade",
      button.Default,
      button.DefaultSize(t.Md),
      False,
      ToggleBox,
      [glui.text("Toggle box")],
    )
  glui.column([
    glui.row([
      glui.text("Spring switch"),
      switch.switch_animated("spring", model.checked, False, SetChecked)
        |> glui.label("Spring switch"),
    ])
      |> glui.style([s.items_center(), s.gap(3)]),
    glui.column([])
      |> glui.style([
        s.w_px(160),
        s.h_px(72),
        t.bg(t.Primary),
        s.opacity(opacity),
        s.transition(m.Opacity, over: m.Tween(150, m.EaseOut)),
        s.transition_delay([m.Opacity], milliseconds: 200),
      ]),
    button.button_with(config, button.motion_styles()),
    glui.text("Fade starts after 200 ms")
      |> glui.style([s.text_token("muted"), s.text_px(13)]),
  ])
  |> glui.style([
    theme.light(),
    s.w_percent(100),
    s.h_percent(100),
    s.center(),
    s.items_center(),
    s.gap(4),
    s.bg_token("surface"),
    s.text_token("text"),
    ..theme.apply_palette(theme.neutral_light())
  ])
}
