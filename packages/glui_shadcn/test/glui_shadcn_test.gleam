import base_test
import boolean_controls_test
import combobox_command_test
import data_test
import gleam/list
import gleam/option.{Some}
import glui/style as s
import glui/theme as core
import glui_shadcn/internal/control
import glui_shadcn/theme
import glui_shadcn/tokens as t
import groups_test
import markdown_test
import pickers_test
import presentation_test
import select_menu_test
import surfaces_test

pub fn main() {
  scales()
  colors()
  palettes()
  cascade()
  base_test.run()
  data_test.run()
  presentation_test.run()
  markdown_test.run()
  boolean_controls_test.run()
  groups_test.run()
  surfaces_test.run()
  select_menu_test.run()
  combobox_command_test.run()
  pickers_test.run()
}

fn scales() {
  let spaces = [
    t.Space0,
    t.Space1,
    t.Space2,
    t.Space3,
    t.Space4,
    t.Space5,
    t.Space6,
    t.Space8,
    t.Space10,
    t.Space12,
    t.Space16,
  ]
  assert list.map(spaces, t.space_px)
    == [0, 4, 8, 12, 16, 20, 24, 32, 40, 48, 64]
  assert t.padding(t.Space3) == s.Padding(12)
  assert t.gap(t.Space2) == s.Gap(8)
  let radii = [
    t.RadiusNone,
    t.RadiusXs,
    t.RadiusSm,
    t.RadiusMd,
    t.RadiusLg,
    t.RadiusXl,
    t.RadiusFull,
  ]
  assert list.map(radii, t.radius_px) == [0, 4, 6, 8, 12, 16, 9999]
  assert t.corners() == s.corners_continuous()
  assert t.rounded_continuous(t.RadiusNone) == [s.rounded_px(0)]
  assert t.rounded_continuous(t.RadiusFull) == [s.rounded_px(9999)]
  list.each([t.RadiusXs, t.RadiusSm, t.RadiusMd, t.RadiusLg, t.RadiusXl], fn(r) {
    assert t.rounded_continuous(r)
      == [
        s.rounded_px(t.radius_px(r)),
        s.corners_continuous(),
      ]
  })
  let sizes = [t.Xs, t.Sm, t.Md, t.Lg]
  assert list.map(sizes, t.control_height) == [28, 32, 40, 44]
  assert list.map(sizes, t.icon_size) == [12, 16, 20, 24]
  let fonts = [
    t.TextXs,
    t.TextSm,
    t.TextBase,
    t.TextLg,
    t.TextXl,
    t.Text2xl,
    t.Text3xl,
    t.Text4xl,
  ]
  assert list.map(fonts, t.text_px) == [12, 14, 16, 18, 20, 24, 30, 36]
  assert list.map([t.Tight, t.Snug, t.Normal, t.Relaxed], t.line_height_percent)
    == [120, 140, 150, 160]
  assert list.map([t.Regular, t.Medium, t.Semibold, t.Bold], t.weight_value)
    == [400, 500, 600, 700]
  let durations = [
    t.DurationInstant,
    t.DurationFast,
    t.DurationNormal,
    t.DurationModerate,
    t.DurationSlow,
  ]
  assert list.map(durations, t.duration_ms(_, False)) == [0, 100, 150, 200, 300]
  assert list.map(durations, t.duration_ms(_, True)) == [0, 0, 0, 0, 0]
  assert t.elevation(t.ElevationLg) == [s.shadow_lg(), s.shadow_lg_contact()]
  assert t.elevation(t.ElevationNone)
    == [s.Outset(0, 0, 0, 0, 0), s.Contact(0, 0, 0, 0, 0)]
}

fn colors() {
  assert t.bg(t.Primary) == s.bg_token("accent")
  assert t.text(t.PrimaryForeground) == s.text_token("on_accent")
  assert t.bg(t.Accent) == s.bg_token("hover")
  assert t.bg(t.Muted) == t.bg(t.Secondary)
  assert t.text(t.MutedForeground) == s.text_token("muted")
  assert t.border(t.Input) == s.border_px_token(1, "border_input")
  assert t.border_with(t.Hairline, t.BorderSubtle)
    == s.hairline_token("border_subtle")
  assert t.border_with(t.Border2, t.Destructive)
    == s.border_px_token(2, "danger")
  assert t.inner_border(t.Input) == s.inner_border_px_token(1, "border_input")
  assert t.inner_border_with(t.Hairline, t.BorderSubtle)
    == s.inner_hairline_token("border_subtle")
  assert t.inner_border_with(t.Border2, t.Destructive)
    == s.inner_border_px_token(2, "danger")
  assert t.focus_visible()
    == s.focus_visible([s.ring_token(2, 2, "focus_ring")])
  list.each(
    [
      t.Foreground,
      t.CardForeground,
      t.PopoverForeground,
      t.SecondaryForeground,
      t.AccentForeground,
    ],
    fn(role) {
      assert t.text(role) == s.text_token("text")
    },
  )
  let surfaces = [
    t.Background,
    t.Card,
    t.Popover,
    t.Secondary,
    t.DestructiveSurface,
    t.InfoSurface,
    t.SuccessSurface,
    t.WarningSurface,
    t.Scrim,
  ]
  assert list.map(surfaces, t.color_token)
    == [
      "surface",
      "panel",
      "elevated",
      "subtle",
      "danger_surface",
      "info_surface",
      "success_surface",
      "warning_surface",
      "scrim",
    ]
}

fn palettes() {
  assert theme.apply_palette(theme.palette()) == []
  let custom =
    theme.Palette(
      ..theme.palette(),
      primary: Some(0x123456),
      secondary: Some(0xAAAAAA),
      muted: Some(0xBBBBBB),
      accent: Some(0xCCCCCC),
      ring: Some(0),
    )
  assert theme.apply_palette(custom)
    == [
      core.token("accent", 0x123456),
      core.token("subtle", 0xBBBBBB),
      core.token("hover", 0xCCCCCC),
      core.token("focus_ring", 0),
    ]
  let light = theme.apply_palette(theme.neutral_light())
  let dark = theme.apply_palette(theme.neutral_dark())
  assert list.contains(light, core.token("surface", 0xFFFFFF))
  assert list.contains(light, core.token("accent", 0x171717))
  assert list.contains(light, core.token("on_accent", 0xFAFAFA))
  assert list.contains(dark, core.token("surface", 0x0A0A0A))
  assert list.contains(dark, core.token("accent", 0xFAFAFA))
  assert list.contains(dark, core.token("on_accent", 0x171717))
}

fn cascade() {
  let base = [s.h_px(24), t.bg(t.Background)]
  let variant = [t.bg(t.Primary)]
  let overrides = [s.h_px(48), s.disabled([t.bg(t.Muted)])]
  assert control.compose(
      base,
      variant,
      control.sizing(t.Md),
      control.interactions(),
      overrides,
    )
    == [
      s.h_px(24),
      t.bg(t.Background),
      t.bg(t.Primary),
      s.h_px(40),
      s.px(4),
      t.focus_visible(),
      control.disabled(),
      control.feedback(),
      s.h_px(48),
      s.disabled([t.bg(t.Muted)]),
    ]
}
