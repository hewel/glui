import { style } from "lusx-ts"
import * as s from "lusx-ts/s"
import * as c from "lusx-ts/c"
import { container, error, line, muted, onPrimaryContainer, primaryContainer } from "../theme.ts"

const panel = style([s.wFull, s.maxWPx(336)])

export const datesStyles = {
  label: style([s.fontSemibold]),
  panel,
  monthBar: style([s.flex, s.itemsCenter, s.justifyBetween, s.gap(2), s.mbPx(6)]),
  week: style([s.grid, s.gridCols(7), s.gapPx(2), s.mbPx(2)]),
  weekday: style([s.flex, s.itemsCenter, s.justifyCenter, s.hPx(20), s.textXs, s.color(c.var(muted))]),
  day: style([s.wFull, s.hPx(30), s.p(0), s.roundedPx(8), s.flex, s.itemsCenter, s.justifyCenter]),
  selectedDay: style([s.bg(c.var(primaryContainer)), s.color(c.var(onPrimaryContainer))]),
  disabledDay: style([s.ariaDisabled([s.color(c.var(muted)), s.cursorDefault])]),
  maintenance: style([s.relative]),
  strike: style([s.absolute, s.left(0), s.wFull, s.topPx(9), s.hPx(1), s.bg(c.current), s.pointerEventsNone]),
  inline: style([s.flex, s.itemsCenter, s.gap(2), s.wFull, s.maxWPx(336)]),
  inlineInput: style([s.flex1, s.minW(0)]),
  inlineButton: style([s.shrink0]),
  picker: style([s.relative, s.wFull, s.maxWPx(336)]),
  popup: style([
    s.absolute, s.z(1), s.insetX(0), s.topPx(44), s.pPx(10), s.border, s.borderColor(c.var(line)),
    s.roundedPx(16), s.bg(c.var(container)),
  ]),
  segments: style([s.flex, s.itemsCenter, s.gap(2), s.wFull, s.maxWPx(292)]),
  segment: style([s.flex, s.flexCol, s.flexAuto, s.wFrac(4, 13), s.minW(0), s.gapPx(6), s.color(c.var(muted)), s.textXs]),
  firstSegment: style([s.wFrac(5, 13)]),
  centered: style([s.textCenter]),
  invalid: style([s.aria("invalid", "true", [s.borderColor(c.var(error))])]),
  otp: style([s.flex, s.itemsCenter, s.gap(2), s.wFull, s.maxWPx(304)]),
  otpSlot: style([s.flex1, s.minW(0), s.p(0), s.textCenter]),
  otpGap: style([s.mlPx(6)]),
}
