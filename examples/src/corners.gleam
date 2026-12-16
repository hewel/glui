import gleam/int
import glui
import glui/style as s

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
    s.rounded_px(10),
    s.corners_continuous(),
    s.text_px(13),
    case active {
      True -> s.bg(0x111827)
      False -> s.bg(0xe2e8f0)
    },
    case active {
      True -> s.text_color(0xf9fafb)
      False -> s.text_color(0x1e293b)
    },
    s.hover([
      case active {
        True -> s.bg(0x1f2937)
        False -> s.bg(0xcbd5e1)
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
          |> glui.style([s.text_px(16), s.bold(), s.text_color(0xf8fafc)]),
        glui.text("R = " <> int.to_string(radius) <> "px")
          |> glui.style([s.text_px(12), s.text_color(0x94a3b8)]),
      ])
      |> glui.style([
        s.w_px(w),
        s.h_px(h),
        s.center(),
        s.items_center(),
        s.gap(1),
        s.rounded_px(radius),
        shape,
        s.gradient_angle(0x1e293b, 0x0f172a, 145),
        s.border(1, 0x334155),
        s.shadow_lg(),
      ]),
    ])
    |> glui.style([s.w_px(252), s.h_px(210), s.center(), s.items_center()]),
    glui.text(subtitle)
    |> glui.style([s.text_px(12), s.text_color(0x475569)]),
  ])
  |> glui.style([
    s.p(4),
    s.gap(2),
    s.grow(),
    s.items_center(),
    s.rounded_px(20),
    s.corners_continuous(),
    s.bg(0xffffff),
    s.border(1, 0xe2e8f0),
    s.shadow_sm(),
  ])
}

fn overlay_diff_card(w: Int, h: Int, radius: Int) -> glui.Node(Msg) {
  glui.column([
    glui.column([
      glui.column([
        // Bright coral circular base exposes exact shoulder cutout of Continuous.
        glui.column([])
          |> glui.style([
            s.w_px(w),
            s.h_px(h),
            s.rounded_px(radius),
            s.corners_round(),
            s.bg(0xff2d55),
          ]),
        glui.column([
          glui.text("Overlay Diff")
            |> glui.style([s.text_px(15), s.bold(), s.text_color(0xf8fafc)]),
          glui.text("Red = Round - Continuous")
            |> glui.style([s.text_px(11), s.text_color(0xfda4af)]),
        ])
          |> glui.style([
            s.w_px(w),
            s.h_px(h),
            s.center(),
            s.items_center(),
            s.gap(1),
            s.rounded_px(radius),
            s.corners_continuous(),
            s.bg(0x0f172a),
          ]),
      ])
      |> glui.style([s.stack(), s.w_px(w), s.h_px(h)]),
    ])
    |> glui.style([s.w_px(252), s.h_px(210), s.center(), s.items_center()]),
    glui.text("Continuous eases inward before the arc")
    |> glui.style([s.text_px(12), s.text_color(0xbe123c)]),
  ])
  |> glui.style([
    s.p(4),
    s.gap(2),
    s.grow(),
    s.items_center(),
    s.rounded_px(20),
    s.corners_continuous(),
    s.bg(0xffffff),
    s.border(1, 0xfecdd3),
    s.shadow_sm(),
  ])
}

fn app_icon(label: String, continuous: Bool) -> glui.Node(Msg) {
  glui.column([
    glui.column([
      glui.text("A")
      |> glui.style([s.text_px(28), s.bold(), s.text_color(0xffffff)]),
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
        s.gradient_angle(0x38bdf8, 0x2563eb, 135),
        s.shadow_md(),
      ]),
    glui.text(label)
    |> glui.style([s.text_px(11), s.text_color(0x475569)]),
  ])
  |> glui.style([s.gap(2), s.items_center()])
}

fn specimen_card(title: String, body: glui.Node(Msg)) -> glui.Node(Msg) {
  glui.column([
    glui.text(title)
      |> glui.style([s.text_px(13), s.bold(), s.text_color(0x0f172a)]),
    body,
  ])
  |> glui.style([
    s.p(4),
    s.gap(3),
    s.grow(),
    s.items_center(),
    s.rounded_px(18),
    s.corners_continuous(),
    s.bg(0xffffff),
    s.border(1, 0xe2e8f0),
    s.shadow_sm(),
  ])
}

fn clipped_stripes(continuous: Bool, label: String) -> glui.Node(Msg) {
  glui.column([
    glui.row([
      glui.column([])
        |> glui.style([s.w_px(28), s.h_px(68), s.bg(0x0ea5e9)]),
      glui.column([])
        |> glui.style([s.w_px(28), s.h_px(68), s.bg(0x6366f1)]),
      glui.column([])
        |> glui.style([s.w_px(28), s.h_px(68), s.bg(0xec4899)]),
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
        s.border(1, 0xcbd5e1),
      ]),
    glui.text(label)
    |> glui.style([s.text_px(11), s.text_color(0x475569)]),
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
        s.bg(0xf8fafc),
        s.border_top(3, 0xef4444),
        s.border_right(3, 0x3b82f6),
        s.border_bottom(3, 0x10b981),
        s.border_left(3, 0xf59e0b),
        s.ring_rgba(2, 3, 99, 102, 241, 180),
      ]),
    glui.text(label)
    |> glui.style([s.text_px(11), s.text_color(0x475569)]),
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
            |> glui.style([s.text_px(20), s.bold(), s.text_color(0x0f172a)]),
          glui.text(
            proportion_label(model.proportion)
            <> "  ·  R = "
            <> int.to_string(model.radius)
            <> "px  ·  Figma s = 0.6",
          )
            |> glui.style([s.text_px(13), s.text_color(0x64748b)]),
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
                s.text_color(0xf8fafc),
                s.bg(0x4f46e5),
                s.shadow_md(),
                s.hover([s.corners_round(), s.bg(0x3730a3)]),
              ]),
            glui.text("Hover to Round · Click")
              |> glui.style([s.text_px(11), s.text_color(0x475569)]),
          ])
            |> glui.style([s.gap(2), s.items_center()]),
        ),
      ])
      |> glui.style([s.gap(4)]),
    ])
    |> glui.style([s.w_px(916), s.gap(4), s.stretch()]),
  ])
  |> glui.style([s.p(6), s.items_center(), s.center(), s.bg(0xf1f5f9)])
}
