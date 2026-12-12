import { merge, style } from "lusx-ts"
import * as s from "lusx-ts/s"
import * as c from "lusx-ts/c"
import { error, high, ink, line, muted, onPrimaryContainer, primary, primaryContainer, surface } from "../theme.ts"

const label = style([s.fontSemibold])
const inline = style([s.flexAuto, s.wPx(180), s.minW(0)])
const preview = style([
  s.m(0), s.minW(0), s.pyPx(10), s.px(3), s.border, s.borderColor(c.var(line)),
  s.roundedPx(10), s.bg(c.var(high)), s.color(c.var(ink)),
])
const cropMark = style([s.absolute, s.wPx(9), s.hPx(9), s.color(c.var(muted))])

export const fieldsStyles = {
  label,
  clickableLabel: merge(label, style([s.cursorPointer])),
  invalid: style([s.aria("invalid", "true", [s.borderColor(c.var(error))])]),
  errorStatus: style([s.color(c.var(error))]),
  filePreview: merge(preview, style([
    s.maxH(42), s.overflowAuto, s.textXs, s.leadingRelaxed,
    s.focusVisible([s.borderColor(c.var(primary))]),
  ])),
  notesPreview: merge(preview, style([s.overflowXAuto])),
  inline,
  inkList: style([s.p(0), s.m(0)]),
  inkResult: style([s.flex, s.gapPx(10), s.itemsCenter, s.minH(9), s.border0, s.borderT, s.borderColor(c.var(line))]),
  swatch: (hex: string) => style([s.shrink0, s.size(5), s.roundedPx(6), s.bg(c.hex(hex))]),
  inkHex: style([s.mlAuto, s.color(c.var(muted))]),
  proofTitle: style([s.pyPx(10), s.border0, s.borderT, s.borderColor(c.var(line)), s.textBase, s.fontSemibold]),
  passwordShell: merge(inline, style([s.relative])),
  passwordText: style([s.textPx(14), s.leadingRelaxed]),
  passwordHidden: style([s.color(c.transparent)]),
  passwordMask: style([
    s.absolute, s.top(0), s.bottom(0), s.leftPx(13), s.rightPx(13), s.flex, s.itemsCenter,
    s.overflowHidden, s.pointerEventsNone, s.selectNone, s.color(c.var(ink)),
  ]),
  textarea: style([s.hAuto, s.minH(24), s.py(2), s.placeholder([s.color(c.var(muted))])]),
  option: style([
    s.flex, s.gap(2), s.itemsCenter, s.px(3), s.minH(10), s.roundedPx(10), s.bg(c.var(high)), s.cursorPointer,
    s.data("checked", "true", [s.bg(c.var(primaryContainer)), s.color(c.var(onPrimaryContainer))]),
  ]),
  nativeChoice: style([s.flexNone, s.cursorPointer]),
  radio: style([s.size(4)]),
  printPreview: style([s.p(3), s.roundedPx(10), s.bg(c.var(high)), s.color(c.var(ink))]),
  proofPage: style([
    s.relative, s.flex, s.itemsCenter, s.justifyCenter, s.minH(16), s.border,
    s.borderColor(c.var(line)), s.bg(c.var(surface)), s.fontSemibold,
  ]),
  cropTopLeft: merge(cropMark, style([s.top(1), s.left(1), s.border0, s.borderT, s.borderL])),
  cropTopRight: merge(cropMark, style([s.top(1), s.right(1), s.border0, s.borderT, s.borderR])),
  cropBottomLeft: merge(cropMark, style([s.bottom(1), s.left(1), s.border0, s.borderB, s.borderL])),
  cropBottomRight: merge(cropMark, style([s.bottom(1), s.right(1), s.border0, s.borderB, s.borderR])),
  proofStrip: style([s.flex, s.mtPx(6), s.h(2)]),
  stripInk: (hex: string) => style([s.flex1, s.bg(c.hex(hex))]),
  sheet: style([s.grid, s.gridCols(2), s.gap(1), s.minH(23), s.pPx(6), s.border, s.borderColor(c.var(line)), s.roundedPx(10)]),
  singleSheet: style([s.gridCols(1)]),
  sheetCell: style([
    s.flex, s.itemsCenter, s.justifyCenter, s.roundedPx(6), s.bg(c.var(high)), s.color(c.var(muted)), s.textXs,
  ]),
}
