import { attrs, colorVar, lenVar, merge, style, toClassString as cls } from "lusx-ts"
import * as c from "lusx-ts/c"
import * as s from "lusx-ts/s"
import { common, theme, ink, muted, line, outline, surface, container, highest, primary, onPrimary, primaryContainer, onPrimaryContainer } from "./theme.ts"

const artInk = colorVar("--print-ink")
const artBar = colorVar("--print-bar")
const barRadius = lenVar("--bar-radius")
const center = style([s.flex, s.itemsCenter])
const group = merge(center, style([s.gapPx(12)]))
const row = merge(group, style([s.justifyBetween]))
const clearButton = merge(common.button, style([s.p(0), s.bg(c.transparent), s.color(c.var(ink))]))
const fieldRow = merge(row, style([s.wFull, s.hPx(62), s.fontSemibold, s.border0, s.borderT, s.borderColor(c.var(line))]))
const selected = style([s.bg(c.var(primaryContainer)), s.color(c.var(onPrimaryContainer))])
const item = style([
  s.flex1, s.hPx(28), s.roundedPx(8), s.fontMedium, s.color(c.var(muted)),
  s.aria("checked", "true", [s.bg(c.var(primaryContainer)), s.color(c.var(onPrimaryContainer)), s.fontSemibold]),
  s.data("selected", "true", [s.bg(c.var(primaryContainer)), s.color(c.var(onPrimaryContainer)), s.fontSemibold]),
])
const track = style([
  s.boxBorder, s.flex, s.itemsCenter, s.pxPx(4), s.wPx(44), s.hPx(24), s.roundedFull,
  s.border, s.borderColor(c.var(outline)), s.bg(c.var(highest)),
])
const knob = style([s.wPx(14), s.hPx(14), s.roundedFull, s.bg(c.var(outline))])
const progress = style([s.hPx(6), s.roundedFull, s.bg(c.var(highest))])
const label = style([s.block, s.fontSemibold])
const mutedText = style([s.color(c.var(muted))])
const poster = style([
  s.boxBorder, s.flex, s.flexCol, s.justifyBetween, s.flex1, s.minW(0), s.hPx(496), s.pPx(32), s.roundedPx(22),
  s.bg(c.var(artInk)), s.color(c.hex("#fffce9")),
  s.data("inverted", "true", [s.bg(c.hex("#fffce9")), s.color(c.var(artInk)), s.setColor(artBar, c.var(artInk))]),
  s.media("(max-width: 880px)", [s.pPx(22)]),
  s.media("(max-width: 720px)", [s.flexNone, s.hPx(280), s.pxPx(20), s.pyPx(16)]),
])
const chip = style([s.block, s.wPx(28), s.hPx(28), s.roundedPx(5), s.bg(c.var(artInk))])
const paint = (hex: string) => style([s.setColor(artInk, c.hex(hex))])
export const posterAttrs = (hex: string) => attrs(poster, paint(hex))
export const chipAttrs = (hex: string) => attrs(chip, paint(hex))

// Each frame repeats independently, so appending bars leaves the earlier bars unchanged.
const bar = style([s.flex1, s.bg(c.var(artBar)), s.roundedVar(barRadius)])
const patterns: Record<string, string[]> = {
  wave: [
    style([s.hPct(21)]), style([s.hPct(39)]), style([s.hPct(68)]), style([s.hPct(91)]),
    style([s.hFull]), style([s.hPct(88)]), style([s.hPct(61)]), style([s.hPct(33)]),
    style([s.hPct(16)]), style([s.hPct(26)]), style([s.hPct(46)]), style([s.hPct(37)]),
  ].map(height => cls(bar, height)),
  steps: [style([s.hPct(25)]), style([s.hPct(50)]), style([s.hPct(75)]), style([s.hFull])].map(height => cls(bar, height)),
  peak: [
    style([s.hPct(12)]), style([s.hPct(34)]), style([s.hPct(56)]), style([s.hPct(78)]),
    style([s.hFull]), style([s.hPct(78)]), style([s.hPct(56)]), style([s.hPct(34)]),
  ].map(height => cls(bar, height)),
}
export function barClass(pattern: string, index: number) {
  const period = patterns[pattern]
  return period[index % period.length]
}

export const parts = {
  row, progress, item, track, knob,
  trackOn: merge(track, style([s.pxPx(2), s.justifyEnd, s.bg(c.var(primary)), s.borderColor(c.var(primary))])),
  knobOn: merge(knob, style([s.wPx(18), s.hPx(18), s.bg(c.var(onPrimary))])),
  fill: merge(progress, style([s.bg(c.var(primary))])),
  swatch: merge(group, style([s.wFull, s.hPx(48), s.pxPx(12), s.roundedPx(6), s.aria("pressed", "true", [s.bg(c.var(highest))])])),
  segments: style([s.flex, s.roundedPx(10), s.pPx(3), s.gapPx(3), s.bg(c.var(surface))]),
  tab: merge(clearButton, style([
    s.flex1, s.hPx(44), s.color(c.var(muted)), s.roundedNone, s.border0, s.borderB, s.borderColor(c.var(line)), s.textPx(14),
    s.ariaSelected([s.bg(c.transparent), s.color(c.var(primary)), s.borderColor(c.var(primary)), s.fontBold]),
  ])),
  bars: merge(center, style([s.gapPx(4), s.setLenPx(barRadius, 0), s.data("round", "true", [s.setLenPx(barRadius, 60)])])),
}

// Static projections are shared by all frontends, including Gleam via its FFI.
export const editor = {
  root: cls(theme, style([
    s.absolute, s.inset(0), s.overflowAuto, s.flex, s.flexCol, s.bg(c.var(container)), s.color(c.var(ink)),
    s.textPx(14), s.leadingNormal, s.fontMedium, s.setColor(artBar, c.hex("#d8f597")),
  ])),
  top: cls(row, style([
    s.boxBorder, s.flexNone, s.minH(16), s.flexWrap, s.pxPx(22), s.pyPx(10), s.border0, s.borderB, s.borderColor(c.var(line)),
    s.media("(max-width: 720px)", [s.gapPx(8), s.pxPx(16), s.pyPx(12)]),
  ])),
  brand: cls(group), heading: cls(common.heading),
  engine: cls(mutedText, style([s.border0, s.borderL, s.borderColor(c.var(line)), s.plPx(12), s.textPx(12)])),
  tools: cls(center, style([s.gapPx(18), s.media("(max-width: 720px)", [s.gapPx(12), s.flexWrap])])),
  catalog: cls(style([s.flex1, s.minH(0), s.media("(max-width: 720px)", [s.flexNone])])),
  changePage: cls(common.button, selected), reset: cls(common.button, common.plain, mutedText),
  workspace: cls(style([
    s.boxBorder, s.flex, s.flexNone, s.wFull, s.mxAuto, s.maxWPx(1040), s.gapPx(36), s.pPx(28),
    s.media("(max-width: 880px)", [s.gapPx(24), s.pPx(22)]),
    s.media("(max-width: 720px)", [s.flexCol, s.gapPx(16), s.pPx(16)]),
  ])),
  caption: cls(style([
    s.hPx(84), s.truncate, s.textPx(48), s.fontNormal, s.leadingTight,
    s.data("size", "32", [s.textPx(32)]), s.data("size", "64", [s.textPx(64)]),
    s.data("bold", "true", [s.fontBold]), s.data("align", "center", [s.textCenter]), s.data("align", "right", [s.textRight]),
  ])),
  legend: cls(row, style([s.border0, s.borderT, s.borderColor(c.current), s.ptPx(16), s.media("(max-width: 720px)", [s.ptPx(8), s.textPx(13)])])),
  bars: cls(parts.bars, style([s.hPx(238), s.media("(max-width: 720px)", [s.hPx(110)])])),
  editor: cls(style([s.flex1, s.minW(0), s.media("(max-width: 720px)", [s.flexNone])])),
  tabs: cls(style([s.flex])), tab: cls(parts.tab),
  panel: cls(style([s.ptPx(26), s.media("(max-width: 720px)", [s.ptPx(16)])])),
  field: cls(style([s.mbPx(24), s.media("(max-width: 720px)", [s.mbPx(16)])])),
  label: cls(label, style([s.mbPx(10)])), countLabel: cls(label),
  row: cls(row), segments: cls(parts.segments), item: cls(clearButton, item),
  pattern: cls(center, item, style([s.cursorPointer, s.justifyCenter, s.gapPx(8)])),
  radio: cls(common.radio), checkbox: cls(common.check),
  stepper: cls(center), step: cls(common.button, style([s.wPx(34), s.p(0), s.bg(c.var(highest)), s.textPx(18)])),
  count: cls(style([s.wPx(54), s.textCenter, s.textPx(18), s.fontSemibold])),
  progress: cls(progress, style([s.mtPx(16)])), fill: cls(parts.fill),
  toggle: cls(clearButton, row), option: cls(clearButton, fieldRow), round: cls(fieldRow, style([s.cursorPointer])),
  track: cls(track), trackOn: cls(parts.trackOn), knob: cls(knob), knobOn: cls(parts.knobOn),
  advanced: cls(style([s.pxPx(16), s.bg(c.var(highest)), s.roundedPx(8)])),
  action: cls(style([s.color(c.var(primary)), s.fontSemibold])), reverse: cls(common.button, common.plain),
  input: cls(common.field), search: cls(common.field, style([s.flex1])), clear: cls(common.button, style([s.shrink0])),
  muted: cls(mutedText), palette: cls(style([s.mtPx(8), s.hPx(240), s.overflowYAuto])),
  swatch: cls(clearButton, parts.swatch), name: cls(style([s.wPx(64), s.textLeft])),
  hex: cls(mutedText, style([s.textPx(12)])), picked: cls(style([s.mlAuto, s.color(c.var(primary)), s.fontSemibold])),
  empty: cls(common.reset, mutedText, style([s.textCenter, s.pyPx(48), s.pxPx(12)])),
}
