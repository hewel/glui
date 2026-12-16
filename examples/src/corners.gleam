import gleam/int
import glui
import glui/style as s
import lui_theme

pub const window = #("Glui · Continuous Corners", 980, 680)

pub type Proportion {
  Square
  Card
  Blend
  Capsule
}

pub type Model {
  Model(radius: Int, proportion: Proportion, clicks: Int)
}

pub type Msg {
  SetRadius(Int)
  SetProportion(Proportion)
  HitTile
  Reset
}

pub fn init() -> Model {
  Model(radius: 56, proportion: Square, clicks: 0)
}

pub fn update(model: Model, msg: Msg) -> Model {
  case msg {
    SetRadius(r) -> Model(..model, radius: r)
    SetProportion(p) -> Model(..model, proportion: p)
    HitTile -> Model(..model, clicks: model.clicks + 1)
    Reset -> init()
  }
}

fn box_dims(proportion: Proportion) -> #(Int, Int) {
  case proportion {
    Square -> #(192, 192)
    Card -> #(232, 160)
    Blend -> #(232, 128)
    Capsule -> #(232, 112)
  }
}

fn proportion_label(proportion: Proportion) -> String {
  case proportion {
    Square -> "Square 192x192"
    Card -> "Card 232x160"
    Blend -> "Blend 232x128"
    Capsule -> "Capsule 232x112"
  }
}

fn pill_button(label: String, active: Bool, msg: Msg) -> glui.Node(Msg) {
  glui.button(label)
  |> glui.on_click(msg)
  |> glui.style([
    s.px(3),
    s.py(2),
    s.rounded_px(6),
    s.text_px(13),
    s.weight(500),
    case active {
      True -> s.bg(0x18181b)
      False -> s.bg(lui_theme.panel_light)
    },
    case active {
      True -> s.text_color(lui_theme.panel_light)
      False -> s.text_color(lui_theme.ink_light_fg)
    },
    case active {
      True -> s.border(1, 0x18181b)
      False -> s.border_rgba(1, 9, 9, 11, 34)
    },
    s.hover([
      case active {
        True -> s.bg(0x2e2e33)
        False -> s.bg(lui_theme.subtle_light)
      },
    ]),
  ])
}

fn hero_card(
  title: String,
  subtitle: String,
  w: Int,
  h: Int,
  radius: Int,
  continuous: Bool,
) -> glui.Node(Msg) {
  let shape = case continuous {
    True -> s.corners_continuous()
    False -> s.corners_round()
  }
  glui.column([
    glui.column([
      glui.column([
        glui.text(title)
          |> glui.style([
            s.text_px(16),
            s.bold(),
            s.text_color(lui_theme.ink_dark_fg),
          ]),
        glui.text("R = " <> int.to_string(radius) <> "px")
          |> glui.attr("font", "monospace")
          |> glui.style([
            s.text_px(12),
            s.tabular_nums(),
            s.text_color(lui_theme.muted_dark),
          ]),
      ])
      |> glui.style([
        s.w_px(w),
        s.h_px(h),
        s.center(),
        s.items_center(),
        s.gap(1),
        s.rounded_px(radius),
        shape,
        s.gradient_angle(0x27272a, lui_theme.bg_dark, 145),
        s.border(1, lui_theme.border_dark),
        s.shadow_rgba(0, 8, 20, -6, 0x09090b38),
      ]),
    ])
    |> glui.style([s.w_px(252), s.h_px(210), s.center(), s.items_center()]),
    glui.text(subtitle)
    |> glui.style([s.text_px(12), s.text_color(lui_theme.muted_light)]),
  ])
  |> glui.style([
    s.p(4),
    s.gap(2),
    s.grow(),
    s.items_center(),
    s.rounded_px(8),
    s.corners_continuous(),
    s.bg(lui_theme.panel_light),
    s.border_rgba(1, 9, 9, 11, 26),
  ])
}

fn overlay_diff_card(w: Int, h: Int, radius: Int) -> glui.Node(Msg) {
  glui.column([
    glui.column([
      glui.column([
        // Bright crimson circular base exposes exact shoulder cutout of Continuous.
        glui.column([])
          |> glui.style([
            s.w_px(w),
            s.h_px(h),
            s.rounded_px(radius),
            s.corners_round(),
            s.bg(0xdc2626),
          ]),
        glui.column([
          glui.text("Overlay Diff")
            |> glui.style([
              s.text_px(15),
              s.bold(),
              s.text_color(lui_theme.ink_dark_fg),
            ]),
          glui.text("Red = Round - Continuous")
            |> glui.attr("font", "monospace")
            |> glui.style([s.text_px(11), s.text_color(0xfca5a5)]),
        ])
          |> glui.style([
            s.w_px(w),
            s.h_px(h),
            s.center(),
            s.items_center(),
            s.gap(1),
            s.rounded_px(radius),
            s.corners_continuous(),
            s.bg(lui_theme.bg_dark),
          ]),
      ])
      |> glui.style([s.stack(), s.w_px(w), s.h_px(h)]),
    ])
    |> glui.style([s.w_px(252), s.h_px(210), s.center(), s.items_center()]),
    glui.text("Continuous eases inward before the arc")
    |> glui.style([s.text_px(12), s.weight(500), s.text_color(0xb91c1c)]),
  ])
  |> glui.style([
    s.p(4),
    s.gap(2),
    s.grow(),
    s.items_center(),
    s.rounded_px(8),
    s.corners_continuous(),
    s.bg(lui_theme.panel_light),
    s.border_rgba(1, 9, 9, 11, 26),
  ])
}

fn app_icon(label: String, continuous: Bool) -> glui.Node(Msg) {
  glui.column([
    glui.column([
      glui.text("A")
      |> glui.style([
        s.text_px(28),
        s.bold(),
        s.text_color(lui_theme.panel_light),
      ]),
    ])
      |> glui.style([
        s.w_px(68),
        s.h_px(68),
        s.center(),
        s.items_center(),
        s.rounded_px(17),
        case continuous {
          True -> s.corners_continuous()
          False -> s.corners_round()
        },
        s.gradient_angle(0x27272a, lui_theme.bg_dark, 145),
        s.shadow_rgba(0, 6, 14, -3, 0x09090b30),
      ]),
    glui.text(label)
    |> glui.style([s.text_px(11), s.text_color(lui_theme.muted_light)]),
  ])
  |> glui.style([s.gap(2), s.items_center()])
}

fn specimen_card(title: String, body: glui.Node(Msg)) -> glui.Node(Msg) {
  glui.column([
    glui.text(title)
      |> glui.style([
        s.text_px(13),
        s.weight(600),
        s.text_color(lui_theme.ink_light_fg),
      ]),
    body,
  ])
  |> glui.style([
    s.p(4),
    s.gap(3),
    s.grow(),
    s.items_center(),
    s.rounded_px(8),
    s.corners_continuous(),
    s.bg(lui_theme.panel_light),
    s.border_rgba(1, 9, 9, 11, 26),
  ])
}

fn clipped_stripes(continuous: Bool, label: String) -> glui.Node(Msg) {
  glui.column([
    glui.row([
      glui.column([])
        |> glui.style([s.w_px(28), s.h_px(68), s.bg(0x18181b)]),
      glui.column([])
        |> glui.style([s.w_px(28), s.h_px(68), s.bg(0x71717a)]),
      glui.column([])
        |> glui.style([s.w_px(28), s.h_px(68), s.bg(lui_theme.signal)]),
    ])
      |> glui.style([
        s.w_px(84),
        s.h_px(68),
        s.rounded_px(22),
        case continuous {
          True -> s.corners_continuous()
          False -> s.corners_round()
        },
        s.clip(),
        s.border_rgba(1, 9, 9, 11, 38),
      ]),
    glui.text(label)
    |> glui.style([s.text_px(11), s.text_color(lui_theme.muted_light)]),
  ])
  |> glui.style([s.gap(2), s.items_center()])
}

fn border_ring_tile(continuous: Bool, label: String) -> glui.Node(Msg) {
  glui.column([
    glui.column([])
      |> glui.style([
        s.w_px(84),
        s.h_px(68),
        s.rounded_px(22),
        case continuous {
          True -> s.corners_continuous()
          False -> s.corners_round()
        },
        s.bg(lui_theme.bg_light),
        s.border_top(3, 0xc23838),
        s.border_right(3, 0x2d6699),
        s.border_bottom(3, 0x2f7a4d),
        s.border_left(3, 0xb86e18),
        s.ring_rgba(2, 3, 24, 24, 27, 130),
      ]),
    glui.text(label)
    |> glui.style([s.text_px(11), s.text_color(lui_theme.muted_light)]),
  ])
  |> glui.style([s.gap(2), s.items_center()])
}

pub fn view(model: Model) -> glui.Node(Msg) {
  let #(w, h) = box_dims(model.proportion)

  glui.column([
    glui.column([
      // Header row
      glui.row([
        glui.column([
          glui.text("Continuous Corners · Round vs Smooth")
            |> glui.style([
              s.text_px(20),
              s.weight(600),
              s.tracking(-15),
              s.text_color(lui_theme.ink_light_fg),
            ]),
          glui.text(
            proportion_label(model.proportion)
            <> "  ·  R = "
            <> int.to_string(model.radius)
            <> "px  ·  Figma s = 0.6",
          )
            |> glui.attr("font", "monospace")
            |> glui.style([
              s.text_px(12),
              s.tabular_nums(),
              s.text_color(lui_theme.muted_light),
            ]),
        ])
        |> glui.style([s.gap(1), s.items_start()]),
        glui.row([
          pill_button("16px", model.radius == 16, SetRadius(16)),
          pill_button("32px", model.radius == 32, SetRadius(32)),
          pill_button("56px", model.radius == 56, SetRadius(56)),
          pill_button("72px", model.radius == 72, SetRadius(72)),
        ])
        |> glui.style([s.gap(2)]),
      ])
      |> glui.style([s.between(), s.items_center()]),

      // Proportion controls
      glui.row([
        pill_button("Square", model.proportion == Square, SetProportion(Square)),
        pill_button("Card", model.proportion == Card, SetProportion(Card)),
        pill_button("Blend", model.proportion == Blend, SetProportion(Blend)),
        pill_button(
          "Capsule",
          model.proportion == Capsule,
          SetProportion(Capsule),
        ),
        pill_button("Reset", False, Reset),
      ])
      |> glui.style([s.gap(2), s.start()]),

      // Hero side-by-side + overlay diff
      glui.row([
        hero_card(
          "Round",
          "Circular arc (border-radius)",
          w,
          h,
          model.radius,
          False,
        ),
        overlay_diff_card(w, h, model.radius),
        hero_card(
          "Continuous",
          "Cubic shoulders + central arc",
          w,
          h,
          model.radius,
          True,
        ),
      ])
      |> glui.style([s.gap(4)]),

      // UI specimens row
      glui.row([
        specimen_card(
          "App Icon (25% R)",
          glui.row([app_icon("Round", False), app_icon("Continuous", True)])
            |> glui.style([s.gap(4), s.center()]),
        ),
        specimen_card(
          "4-Color Border + Ring",
          glui.row([
            border_ring_tile(False, "Round"),
            border_ring_tile(True, "Continuous"),
          ])
            |> glui.style([s.gap(4), s.center()]),
        ),
        specimen_card(
          "Overflow Clip",
          glui.row([
            clipped_stripes(False, "Round"),
            clipped_stripes(True, "Continuous"),
          ])
            |> glui.style([s.gap(4), s.center()]),
        ),
        specimen_card(
          "Hover & Click Morph",
          glui.column([
            glui.button("Hits: " <> int.to_string(model.clicks))
              |> glui.on_click(HitTile)
              |> glui.style([
                s.w_px(136),
                s.h_px(68),
                s.rounded_px(24),
                s.corners_continuous(),
                s.text_px(14),
                s.bold(),
                s.tabular_nums(),
                s.text_color(lui_theme.panel_light),
                s.bg(0x18181b),
                s.shadow_rgba(0, 6, 14, -3, 0x09090b2a),
                s.hover([
                  s.corners_round(),
                  s.bg(lui_theme.signal),
                  s.text_color(lui_theme.panel_light),
                ]),
              ]),
            glui.text("Hover to Round · Click")
              |> glui.style([s.text_px(11), s.text_color(lui_theme.muted_light)]),
          ])
            |> glui.style([s.gap(2), s.items_center()]),
        ),
      ])
      |> glui.style([s.gap(4)]),
    ])
    |> glui.style([s.w_px(916), s.gap(4), s.stretch()]),
  ])
  |> glui.style([
    s.w_percent(100),
    s.h_percent(100),
    s.p(6),
    s.items_center(),
    s.center(),
    s.bg(lui_theme.bg_light),
  ])
}
