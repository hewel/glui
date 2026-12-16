import glui
import glui/style as s
import glui/theme

// =============================================================================
// Quiet achromatic engineering palette (Graphite Dark / Alabaster Light)
// Neutral gray luminance steps + inverted monochrome primary actions.
// =============================================================================

pub const bg_dark = 0x111113

pub const sunken_dark = 0x0b0b0d

pub const panel_dark = 0x18181b

pub const elevated_dark = 0x222226

pub const subtle_dark = 0x141417

pub const code_bg = 0x0e0e10

pub const border_dark = 0x2c2c31

pub const ink_dark_fg = 0xededef

pub const muted_dark = 0x909098

pub const dim_dark = 0x6c6c75

pub const signal = 0xd9532f

pub const signal_light = 0xc2410c

pub const bg_light = 0xf4f4f5

pub const panel_light = 0xffffff

pub const subtle_light = 0xededef

pub const sunken_light = 0xe4e4e7

pub const ink_light_fg = 0x141416

pub const muted_light = 0x5c5c64

/// Quiet neutral light surface (Alabaster + pure white panels + charcoal ink CTA).
pub fn light(node: glui.Node(msg)) -> glui.Node(msg) {
  node
  |> glui.style([
    theme.light(),
    theme.token("surface", bg_light),
    theme.token("panel", panel_light),
    theme.token("elevated", panel_light),
    theme.token("subtle", subtle_light),
    theme.token("sunken", sunken_light),
    theme.token_rgba("scrim", 9, 9, 11, 102),
    theme.token_rgba("border_subtle", 9, 9, 11, 22),
    theme.token_rgba("border", 9, 9, 11, 38),
    theme.token_rgba("border_input", 9, 9, 11, 58),
    theme.token("border_strong", 0x71717a),
    theme.token("text", ink_light_fg),
    theme.token("muted", muted_light),
    theme.token("disabled", 0xe4e4e7),
    theme.token("disabled_ink", 0x5f5f68),
    theme.token("accent", 0x18181b),
    theme.token("on_accent", panel_light),
    theme.token("accent_hover", 0x2e2e33),
    theme.token("accent_pressed", 0x09090b),
    theme.token("hover", 0xebebee),
    theme.token("control_pressed", 0xdfdfE3),
    theme.token("selection", 0xd4d4d8),
    theme.token("selected_surface", 0xe6e6ea),
    theme.token("selected_ink", ink_light_fg),
    theme.token("focus_ring", 0x52525b),
    theme.token("thumb", panel_light),
    theme.token("info_surface", 0xeaeef5),
    theme.token("info_ink", 0x2c4260),
    theme.token("success_surface", 0xe6f1ea),
    theme.token("success_ink", 0x235238),
    theme.token("warning_surface", 0xf5eedc),
    theme.token("warning_ink", 0x6b4d16),
    theme.token("danger", 0xa8242c),
    theme.token("danger_surface", 0xf7e7e8),
  ])
}

/// Quiet neutral dark surface (Graphite + matte dark panels + crisp white CTA).
pub fn dark(node: glui.Node(msg)) -> glui.Node(msg) {
  node
  |> glui.style([
    theme.dark(),
    theme.token("surface", bg_dark),
    theme.token("panel", panel_dark),
    theme.token("elevated", elevated_dark),
    theme.token("subtle", subtle_dark),
    theme.token("sunken", sunken_dark),
    theme.token_rgba("scrim", 0, 0, 0, 178),
    theme.token_rgba("border_subtle", 255, 255, 255, 22),
    theme.token_rgba("border", 255, 255, 255, 38),
    theme.token_rgba("border_input", 255, 255, 255, 58),
    theme.token("border_strong", 0x71717a),
    theme.token("text", ink_dark_fg),
    theme.token("muted", muted_dark),
    theme.token("disabled", 0x1d1d21),
    theme.token("disabled_ink", 0x82828b),
    theme.token("accent", ink_dark_fg),
    theme.token("on_accent", bg_dark),
    theme.token("accent_hover", 0xffffff),
    theme.token("accent_pressed", 0xd4d4d8),
    theme.token("hover", 0x242429),
    theme.token("control_pressed", 0x2d2d33),
    theme.token("selection", 0x383842),
    theme.token("selected_surface", 0x26262b),
    theme.token("selected_ink", 0xffffff),
    theme.token("focus_ring", 0xa1a1aa),
    theme.token("thumb", ink_dark_fg),
    theme.token("info_surface", 0x1e2530),
    theme.token("info_ink", 0xb8cde4),
    theme.token("success_surface", 0x192820),
    theme.token("success_ink", 0x9cd1b0),
    theme.token("warning_surface", 0x2b2418),
    theme.token("warning_ink", 0xe3c387),
    theme.token("danger", 0xe58a8e),
    theme.token("danger_surface", 0x301c1e),
  ])
}

/// Dynamic palette style list for examples that switch between light and dark modes.
pub fn palette(is_dark: Bool) -> List(s.Style) {
  case is_dark {
    True -> [
      theme.dark(),
      theme.token("surface", bg_dark),
      theme.token("panel", panel_dark),
      theme.token("elevated", elevated_dark),
      theme.token("subtle", subtle_dark),
      theme.token("sunken", sunken_dark),
      theme.token_rgba("scrim", 0, 0, 0, 178),
      theme.token_rgba("border_subtle", 255, 255, 255, 22),
      theme.token_rgba("border", 255, 255, 255, 38),
      theme.token_rgba("border_input", 255, 255, 255, 58),
      theme.token("border_strong", 0x71717a),
      theme.token("text", ink_dark_fg),
      theme.token("muted", muted_dark),
      theme.token("disabled", 0x1d1d21),
      theme.token("disabled_ink", 0x82828b),
      theme.token("accent", ink_dark_fg),
      theme.token("on_accent", bg_dark),
      theme.token("accent_hover", 0xffffff),
      theme.token("accent_pressed", 0xd4d4d8),
      theme.token("hover", 0x242429),
      theme.token("control_pressed", 0x2d2d33),
      theme.token("selection", 0x383842),
      theme.token("selected_surface", 0x26262b),
      theme.token("selected_ink", 0xffffff),
      theme.token("focus_ring", 0xa1a1aa),
      theme.token("thumb", ink_dark_fg),
      theme.token("info_surface", 0x1e2530),
      theme.token("info_ink", 0xb8cde4),
      theme.token("success_surface", 0x192820),
      theme.token("success_ink", 0x9cd1b0),
      theme.token("warning_surface", 0x2b2418),
      theme.token("warning_ink", 0xe3c387),
      theme.token("danger", 0xe58a8e),
      theme.token("danger_surface", 0x301c1e),
    ]
    False -> [
      theme.light(),
      theme.token("surface", bg_light),
      theme.token("panel", panel_light),
      theme.token("elevated", panel_light),
      theme.token("subtle", subtle_light),
      theme.token("sunken", sunken_light),
      theme.token_rgba("scrim", 9, 9, 11, 102),
      theme.token_rgba("border_subtle", 9, 9, 11, 22),
      theme.token_rgba("border", 9, 9, 11, 38),
      theme.token_rgba("border_input", 9, 9, 11, 58),
      theme.token("border_strong", 0x71717a),
      theme.token("text", ink_light_fg),
      theme.token("muted", muted_light),
      theme.token("disabled", 0xe4e4e7),
      theme.token("disabled_ink", 0x5f5f68),
      theme.token("accent", 0x18181b),
      theme.token("on_accent", panel_light),
      theme.token("accent_hover", 0x2e2e33),
      theme.token("accent_pressed", 0x09090b),
      theme.token("hover", 0xebebee),
      theme.token("control_pressed", 0xdfdfe3),
      theme.token("selection", 0xd4d4d8),
      theme.token("selected_surface", 0xe6e6ea),
      theme.token("selected_ink", ink_light_fg),
      theme.token("focus_ring", 0x52525b),
      theme.token("thumb", panel_light),
      theme.token("info_surface", 0xeaeef5),
      theme.token("info_ink", 0x2c4260),
      theme.token("success_surface", 0xe6f1ea),
      theme.token("success_ink", 0x235238),
      theme.token("warning_surface", 0xf5eedc),
      theme.token("warning_ink", 0x6b4d16),
      theme.token("danger", 0xa8242c),
      theme.token("danger_surface", 0xf7e7e8),
    ]
  }
}

/// Apply crisp panel corners (8px continuous).
pub fn card_corners(node: glui.Node(msg)) -> glui.Node(msg) {
  node |> glui.style([s.rounded_px(8), s.corners_continuous()])
}
