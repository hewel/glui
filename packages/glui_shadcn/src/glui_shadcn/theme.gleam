import gleam/option.{type Option, None, Some}
import glui
import glui/style.{type Style}
import glui/subscription.{type Subscription}
import glui/theme as core
import glui_shadcn/tokens as t

pub fn system() -> Style {
  core.system()
}

pub fn light() -> Style {
  core.light()
}

pub fn dark() -> Style {
  core.dark()
}

pub fn high_contrast(node: glui.Node(msg), enabled: Bool) -> glui.Node(msg) {
  core.high_contrast(node, enabled)
}

pub fn system_contrast(then: fn(Bool) -> msg) -> Subscription(msg) {
  core.system_contrast(then)
}

pub fn system_accent(then: fn(Option(Int)) -> msg) -> Subscription(msg) {
  core.system_accent(then)
}

/// Optional 0xRRGGBB overrides. Foreground also covers cards, popovers,
/// secondary and accent surfaces. Muted takes precedence over secondary
/// because both address Glui's single subtle surface.
pub type Palette {
  Palette(
    background: Option(Int),
    foreground: Option(Int),
    card: Option(Int),
    popover: Option(Int),
    sunken: Option(Int),
    primary: Option(Int),
    primary_foreground: Option(Int),
    primary_hover: Option(Int),
    primary_pressed: Option(Int),
    secondary: Option(Int),
    muted: Option(Int),
    muted_foreground: Option(Int),
    accent: Option(Int),
    control_pressed: Option(Int),
    destructive: Option(Int),
    destructive_surface: Option(Int),
    border: Option(Int),
    border_subtle: Option(Int),
    border_strong: Option(Int),
    input: Option(Int),
    ring: Option(Int),
    selected_surface: Option(Int),
    selected_ink: Option(Int),
    selection: Option(Int),
    disabled: Option(Int),
    disabled_ink: Option(Int),
    thumb: Option(Int),
    info_surface: Option(Int),
    info_ink: Option(Int),
    success_surface: Option(Int),
    success_ink: Option(Int),
    warning_surface: Option(Int),
    warning_ink: Option(Int),
    scrim: Option(Int),
  )
}

pub fn palette() -> Palette {
  Palette(
    background: None,
    foreground: None,
    card: None,
    popover: None,
    sunken: None,
    primary: None,
    primary_foreground: None,
    primary_hover: None,
    primary_pressed: None,
    secondary: None,
    muted: None,
    muted_foreground: None,
    accent: None,
    control_pressed: None,
    destructive: None,
    destructive_surface: None,
    border: None,
    border_subtle: None,
    border_strong: None,
    input: None,
    ring: None,
    selected_surface: None,
    selected_ink: None,
    selection: None,
    disabled: None,
    disabled_ink: None,
    thumb: None,
    info_surface: None,
    info_ink: None,
    success_surface: None,
    success_ink: None,
    warning_surface: None,
    warning_ink: None,
    scrim: None,
  )
}

fn prepend(
  styles: List(Style),
  role: t.ColorRole,
  color: Option(Int),
) -> List(Style) {
  case color {
    None -> styles
    Some(rgb) -> [core.token(t.color_token(role), rgb), ..styles]
  }
}

/// Only emit explicit overrides. Set the theme mode separately so unset
/// colors (including the translucent scrim) follow Glui's active palette.
pub fn apply_palette(p: Palette) -> List(Style) {
  let subtle = case p.muted {
    None -> p.secondary
    Some(_) -> p.muted
  }
  []
  |> prepend(t.Scrim, p.scrim)
  |> prepend(t.WarningInk, p.warning_ink)
  |> prepend(t.WarningSurface, p.warning_surface)
  |> prepend(t.SuccessInk, p.success_ink)
  |> prepend(t.SuccessSurface, p.success_surface)
  |> prepend(t.InfoInk, p.info_ink)
  |> prepend(t.InfoSurface, p.info_surface)
  |> prepend(t.Thumb, p.thumb)
  |> prepend(t.DisabledInk, p.disabled_ink)
  |> prepend(t.Disabled, p.disabled)
  |> prepend(t.Selection, p.selection)
  |> prepend(t.SelectedInk, p.selected_ink)
  |> prepend(t.SelectedSurface, p.selected_surface)
  |> prepend(t.Ring, p.ring)
  |> prepend(t.Input, p.input)
  |> prepend(t.BorderStrong, p.border_strong)
  |> prepend(t.BorderSubtle, p.border_subtle)
  |> prepend(t.Border, p.border)
  |> prepend(t.DestructiveSurface, p.destructive_surface)
  |> prepend(t.Destructive, p.destructive)
  |> prepend(t.ControlPressed, p.control_pressed)
  |> prepend(t.Accent, p.accent)
  |> prepend(t.MutedForeground, p.muted_foreground)
  |> prepend(t.Secondary, subtle)
  |> prepend(t.PrimaryPressed, p.primary_pressed)
  |> prepend(t.PrimaryHover, p.primary_hover)
  |> prepend(t.PrimaryForeground, p.primary_foreground)
  |> prepend(t.Primary, p.primary)
  |> prepend(t.Sunken, p.sunken)
  |> prepend(t.Popover, p.popover)
  |> prepend(t.Card, p.card)
  |> prepend(t.Foreground, p.foreground)
  |> prepend(t.Background, p.background)
}

pub fn neutral_light() -> Palette {
  Palette(
    ..palette(),
    background: Some(0xFFFFFF),
    foreground: Some(0x0A0A0A),
    card: Some(0xFFFFFF),
    popover: Some(0xFFFFFF),
    sunken: Some(0xFAFAFA),
    primary: Some(0x171717),
    primary_foreground: Some(0xFAFAFA),
    primary_hover: Some(0x262626),
    primary_pressed: Some(0x404040),
    secondary: Some(0xF5F5F5),
    muted_foreground: Some(0x525252),
    accent: Some(0xE5E5E5),
    control_pressed: Some(0xD4D4D4),
    destructive: Some(0xB91C1C),
    destructive_surface: Some(0xFEF2F2),
    border: Some(0xE5E5E5),
    border_subtle: Some(0xF5F5F5),
    border_strong: Some(0x525252),
    input: Some(0x737373),
    ring: Some(0x404040),
    selected_surface: Some(0xE5E5E5),
    selected_ink: Some(0x171717),
    selection: Some(0xD4D4D4),
    disabled: Some(0xF5F5F5),
    disabled_ink: Some(0x737373),
  )
}

pub fn neutral_dark() -> Palette {
  Palette(
    ..palette(),
    background: Some(0x0A0A0A),
    foreground: Some(0xFAFAFA),
    card: Some(0x171717),
    popover: Some(0x262626),
    sunken: Some(0x000000),
    primary: Some(0xFAFAFA),
    primary_foreground: Some(0x171717),
    primary_hover: Some(0xE5E5E5),
    primary_pressed: Some(0xD4D4D4),
    secondary: Some(0x262626),
    muted_foreground: Some(0xBDBDBD),
    accent: Some(0x404040),
    control_pressed: Some(0x525252),
    destructive: Some(0xFCA5A5),
    destructive_surface: Some(0x450A0A),
    border: Some(0x404040),
    border_subtle: Some(0x262626),
    border_strong: Some(0xA3A3A3),
    input: Some(0x8A8A8A),
    ring: Some(0xD4D4D4),
    selected_surface: Some(0x404040),
    selected_ink: Some(0xFAFAFA),
    selection: Some(0x525252),
    disabled: Some(0x262626),
    disabled_ink: Some(0xA3A3A3),
  )
}
