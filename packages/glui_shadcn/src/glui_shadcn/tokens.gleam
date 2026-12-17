import glui/motion as m
import glui/style.{type Style} as s

pub type Space {
  Space0
  Space1
  Space2
  Space3
  Space4
  Space5
  Space6
  Space8
  Space10
  Space12
  Space16
}

fn units(space: Space) -> Int {
  case space {
    Space0 -> 0
    Space1 -> 1
    Space2 -> 2
    Space3 -> 3
    Space4 -> 4
    Space5 -> 5
    Space6 -> 6
    Space8 -> 8
    Space10 -> 10
    Space12 -> 12
    Space16 -> 16
  }
}

pub fn space_px(space: Space) -> Int {
  units(space) * 4
}

pub fn padding(space: Space) -> Style {
  s.p(units(space))
}

pub fn padding_x(space: Space) -> Style {
  s.px(units(space))
}

pub fn padding_y(space: Space) -> Style {
  s.py(units(space))
}

pub fn gap(space: Space) -> Style {
  s.gap(units(space))
}

pub type Radius {
  RadiusNone
  RadiusXs
  RadiusSm
  RadiusMd
  RadiusLg
  RadiusXl
  RadiusFull
}

pub fn radius_px(radius: Radius) -> Int {
  case radius {
    RadiusNone -> 0
    RadiusXs -> 4
    RadiusSm -> 6
    RadiusMd -> 8
    RadiusLg -> 12
    RadiusXl -> 16
    RadiusFull -> 9999
  }
}

pub fn rounded(radius: Radius) -> Style {
  s.rounded_px(radius_px(radius))
}

pub fn corners() -> Style {
  s.corners_continuous()
}

/// Leave square corners, circles and stadium pills at their native shape.
pub fn rounded_continuous(radius: Radius) -> List(Style) {
  case radius {
    RadiusNone | RadiusFull -> [rounded(radius)]
    RadiusXs | RadiusSm | RadiusMd | RadiusLg | RadiusXl -> [
      rounded(radius),
      corners(),
    ]
  }
}

pub type TextSize {
  TextXs
  TextSm
  TextBase
  TextLg
  TextXl
  Text2xl
  Text3xl
  Text4xl
}

pub fn text_px(size: TextSize) -> Int {
  case size {
    TextXs -> 12
    TextSm -> 14
    TextBase -> 16
    TextLg -> 18
    TextXl -> 20
    Text2xl -> 24
    Text3xl -> 30
    Text4xl -> 36
  }
}

pub type LineHeight {
  Tight
  Snug
  Normal
  Relaxed
}

pub fn line_height_percent(height: LineHeight) -> Int {
  case height {
    Tight -> 120
    Snug -> 140
    Normal -> 150
    Relaxed -> 160
  }
}

pub type Weight {
  Regular
  Medium
  Semibold
  Bold
}

pub fn weight_value(weight: Weight) -> Int {
  case weight {
    Regular -> 400
    Medium -> 500
    Semibold -> 600
    Bold -> 700
  }
}

pub fn typography(
  size: TextSize,
  height: LineHeight,
  weight: Weight,
) -> List(Style) {
  [
    s.text_px(text_px(size)),
    s.line_height(line_height_percent(height)),
    s.weight(weight_value(weight)),
  ]
}

pub type Size {
  Xs
  Sm
  Md
  Lg
}

pub fn control_height(size: Size) -> Int {
  case size {
    Xs -> 28
    Sm -> 32
    Md -> 40
    Lg -> 44
  }
}

pub fn icon_size(size: Size) -> Int {
  case size {
    Xs -> 12
    Sm -> 16
    Md -> 20
    Lg -> 24
  }
}

pub type Density {
  Compact
  Comfortable
  Spacious
}

pub type Elevation {
  ElevationNone
  ElevationXs
  ElevationSm
  ElevationMd
  ElevationLg
}

/// Reset both layers when stepping down from a larger elevation.
pub fn elevation(level: Elevation) -> List(Style) {
  case level {
    ElevationNone -> [
      s.shadow_rgba(0, 0, 0, 0, 0),
      s.shadow_contact(0, 0, 0, 0, 0),
    ]
    ElevationXs -> [s.shadow_xs(), s.shadow_contact(0, 0, 0, 0, 0)]
    ElevationSm -> [s.shadow_sm(), s.shadow_contact(0, 0, 0, 0, 0)]
    ElevationMd -> [s.shadow_md(), s.shadow_md_contact()]
    ElevationLg -> [s.shadow_lg(), s.shadow_lg_contact()]
  }
}

pub type Duration {
  DurationInstant
  DurationFast
  DurationNormal
  DurationModerate
  DurationSlow
}

const fast_ms = 100

const normal_ms = 150

const moderate_ms = 200

const slow_ms = 300

pub const feedback = m.Tween(fast_ms, m.EaseOut)

pub const enter = m.Tween(moderate_ms, m.CubicBezier(0.16, 1.0, 0.3, 1.0))

pub const exit = m.Tween(normal_ms, m.EaseOut)

pub const toggle = m.Spring(moderate_ms)

pub const press = m.Spring(180)

pub fn pulse() -> m.Clip {
  m.clip(from: [m.opacity(100)], steps: [
    m.step(to: [m.opacity(45)], over: m.Tween(900, m.EaseInOut)),
    m.step(to: [m.opacity(100)], over: m.Tween(900, m.EaseInOut)),
  ])
}

pub fn duration_ms(duration: Duration, reduced_motion: Bool) -> Int {
  case reduced_motion, duration {
    True, _ -> 0
    False, DurationInstant -> 0
    False, DurationFast -> fast_ms
    False, DurationNormal -> normal_ms
    False, DurationModerate -> moderate_ms
    False, DurationSlow -> slow_ms
  }
}

pub type ColorRole {
  Background
  Foreground
  Card
  CardForeground
  Popover
  PopoverForeground
  Sunken
  Primary
  PrimaryForeground
  PrimaryHover
  PrimaryPressed
  Secondary
  SecondaryForeground
  Muted
  MutedForeground
  Accent
  AccentForeground
  ControlPressed
  Destructive
  DestructiveSurface
  Border
  BorderSubtle
  BorderStrong
  Input
  Ring
  SelectedSurface
  SelectedInk
  Selection
  Disabled
  DisabledInk
  Thumb
  InfoSurface
  InfoInk
  SuccessSurface
  SuccessInk
  WarningSurface
  WarningInk
  Scrim
}

/// Primary is Glui's brand accent; Accent is the hover surface.
pub fn color_token(role: ColorRole) -> String {
  case role {
    Background -> "surface"
    Foreground
    | CardForeground
    | PopoverForeground
    | SecondaryForeground
    | AccentForeground -> "text"
    Card -> "panel"
    Popover -> "elevated"
    Sunken -> "sunken"
    Primary -> "accent"
    PrimaryForeground -> "on_accent"
    PrimaryHover -> "accent_hover"
    PrimaryPressed -> "accent_pressed"
    Secondary | Muted -> "subtle"
    MutedForeground -> "muted"
    Accent -> "hover"
    ControlPressed -> "control_pressed"
    Destructive -> "danger"
    DestructiveSurface -> "danger_surface"
    Border -> "border"
    BorderSubtle -> "border_subtle"
    BorderStrong -> "border_strong"
    Input -> "border_input"
    Ring -> "focus_ring"
    SelectedSurface -> "selected_surface"
    SelectedInk -> "selected_ink"
    Selection -> "selection"
    Disabled -> "disabled"
    DisabledInk -> "disabled_ink"
    Thumb -> "thumb"
    InfoSurface -> "info_surface"
    InfoInk -> "info_ink"
    SuccessSurface -> "success_surface"
    SuccessInk -> "success_ink"
    WarningSurface -> "warning_surface"
    WarningInk -> "warning_ink"
    Scrim -> "scrim"
  }
}

pub fn bg(role: ColorRole) -> Style {
  s.bg_token(color_token(role))
}

pub fn text(role: ColorRole) -> Style {
  s.text_token(color_token(role))
}

pub type BorderWidth {
  Hairline
  Border1
  Border2
}

pub fn border_with(width: BorderWidth, role: ColorRole) -> Style {
  case width {
    Hairline -> s.hairline_token(color_token(role))
    Border1 -> s.border_px_token(1, color_token(role))
    Border2 -> s.border_px_token(2, color_token(role))
  }
}

pub fn border(role: ColorRole) -> Style {
  border_with(Border1, role)
}

pub fn inner_border_with(width: BorderWidth, role: ColorRole) -> Style {
  case width {
    Hairline -> s.inner_hairline_token(color_token(role))
    Border1 -> s.inner_border_px_token(1, color_token(role))
    Border2 -> s.inner_border_px_token(2, color_token(role))
  }
}

pub fn inner_border(role: ColorRole) -> Style {
  inner_border_with(Border1, role)
}

pub fn ring(role: ColorRole) -> Style {
  s.ring_token(2, 2, color_token(role))
}

pub fn focus_visible() -> Style {
  s.focus_visible([ring(Ring)])
}
