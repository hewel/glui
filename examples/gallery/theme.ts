import { colorVar, merge, style } from "lusx-ts"
import * as c from "lusx-ts/c"
import * as s from "lusx-ts/s"

// z-shell semantic roles. A theme change touches only data-theme on the root.
export const surface = colorVar("--color-surface")
export const container = colorVar("--color-surface-container")
export const high = colorVar("--color-surface-container-high")
export const highest = colorVar("--color-surface-container-highest")
export const ink = colorVar("--color-on-surface")
export const muted = colorVar("--color-on-surface-variant")
export const outline = colorVar("--color-outline")
export const line = colorVar("--color-outline-variant")
export const primary = colorVar("--color-primary")
export const onPrimary = colorVar("--color-on-primary")
export const primaryContainer = colorVar("--color-primary-container")
export const onPrimaryContainer = colorVar("--color-on-primary-container")
export const secondaryContainer = colorVar("--color-secondary-container")
export const onSecondaryContainer = colorVar("--color-on-secondary-container")
export const error = colorVar("--color-error")
export const errorContainer = colorVar("--color-error-container")
export const onErrorContainer = colorVar("--color-on-error-container")

export const theme = style([
  s.setColor(surface, c.hex("#111318")), s.setColor(container, c.hex("#1d2024")),
  s.setColor(high, c.hex("#272a2f")), s.setColor(highest, c.hex("#32353a")),
  s.setColor(ink, c.hex("#e2e2e9")), s.setColor(muted, c.hex("#c3c6cf")),
  s.setColor(outline, c.hex("#8d9199")), s.setColor(line, c.hex("#43474e")),
  s.setColor(primary, c.hex("#a6c8ff")), s.setColor(onPrimary, c.hex("#08305f")),
  s.setColor(primaryContainer, c.hex("#254777")), s.setColor(onPrimaryContainer, c.hex("#d4e3ff")),
  s.setColor(secondaryContainer, c.hex("#3c4759")), s.setColor(onSecondaryContainer, c.hex("#d6e3f8")),
  s.setColor(error, c.hex("#ffb4ab")), s.setColor(errorContainer, c.hex("#93000a")),
  s.setColor(onErrorContainer, c.hex("#ffdad6")),
  s.data("theme", "light", [
    s.setColor(surface, c.hex("#f9f9ff")), s.setColor(container, c.hex("#ededf4")),
    s.setColor(high, c.hex("#e7e8ee")), s.setColor(highest, c.hex("#e1e2e9")),
    s.setColor(ink, c.hex("#191c20")), s.setColor(muted, c.hex("#43474e")),
    s.setColor(outline, c.hex("#74777f")), s.setColor(line, c.hex("#c3c6cf")),
    s.setColor(primary, c.hex("#3c6090")), s.setColor(onPrimary, c.white),
    s.setColor(primaryContainer, c.hex("#d4e3ff")), s.setColor(onPrimaryContainer, c.hex("#224876")),
    s.setColor(secondaryContainer, c.hex("#d8e3f8")), s.setColor(onSecondaryContainer, c.hex("#3d4758")),
    s.setColor(error, c.hex("#ba1a1a")), s.setColor(errorContainer, c.hex("#ffdad6")),
    s.setColor(onErrorContainer, c.hex("#93000a")),
  ]),
])

const box = style([s.boxBorder])
const reset = style([s.boxBorder, s.m(0)])
const focus = style([s.focusVisible([s.borderColor(c.var(primary))])])
const button = merge(reset, focus, style([
  s.hPx(34), s.pxPx(14), s.py(0), s.roundedPx(10), s.border, s.borderColor(c.transparent),
  s.bg(c.var(secondaryContainer)), s.color(c.var(onSecondaryContainer)), s.textPx(13), s.fontSemibold,
  s.cursorPointer, s.hover([s.bg(c.var(highest)), s.color(c.var(ink))]), s.active([s.bg(c.var(line))]),
  s.disabled([s.opacity(38), s.cursorDefault]),
  s.aria("pressed", "true", [s.bg(c.var(primaryContainer)), s.color(c.var(onPrimaryContainer))]),
  s.ariaSelected([s.bg(c.var(primaryContainer)), s.color(c.var(onPrimaryContainer))]),
  s.aria("current", "page", [s.bg(c.var(primaryContainer)), s.color(c.var(onPrimaryContainer))]),
]))
const field = merge(reset, style([
  s.wFull, s.minW(0), s.hPx(38), s.pxPx(12), s.py(0), s.roundedPx(10),
  s.border, s.borderColor(c.var(outline)), s.bg(c.var(surface)), s.color(c.var(ink)),
  s.textPx(14), s.fontMedium, s.placeholder([s.color(c.var(muted))]),
  s.focus([s.borderColor(c.var(primary))]), s.aria("invalid", "true", [s.borderColor(c.var(error))]),
]))
const check = merge(reset, focus, style([s.wPx(18), s.hPx(18), s.p(0), s.cursorPointer, s.roundedPx(4)]))
const heading = merge(reset, style([s.textPx(22), s.leadingTight, s.fontSemibold, s.trackingTight]))

export const common = {
  box, reset, button, field, check, heading,
  radio: merge(check, style([s.roundedFull, s.size(4)])),
  stack: style([s.flex, s.flexCol, s.gapPx(12), s.minW(0)]),
  row: style([s.flex, s.flexWrap, s.itemsCenter, s.gapPx(8)]),
  hint: style([s.textPx(13), s.color(c.var(muted))]),
  status: style([s.textPx(13), s.color(c.var(primary))]),
  plain: style([s.bg(c.transparent), s.color(c.var(primary))]),
  danger: style([s.bg(c.var(errorContainer)), s.color(c.var(onErrorContainer))]),
  filled: style([s.bg(c.var(primary)), s.color(c.var(onPrimary))]),
}
