import { merge, style } from "lusx-ts"
import * as s from "lusx-ts/s"
import * as c from "lusx-ts/c"
import { container, high, highest, ink, line, muted, onPrimaryContainer, primary, primaryContainer } from "../theme.ts"

const panel = style([s.pPx(5), s.border, s.borderColor(c.var(line)), s.roundedPx(14), s.bg(c.var(container))])
const note = style([s.shrink0, s.textPx(12)])

export const collectionsStyles = {
  label: style([s.textPx(13), s.fontSemibold]),
  panel,
  focusablePanel: merge(panel, style([s.pPx(3)])),
  list: style([s.roundedPx(8)]),
  focusableList: style([
    s.border2, s.borderColor(c.transparent),
    s.focus([s.borderColor(c.var(primary))]),
  ]),
  choice: style([
    s.flex, s.wFull, s.unsetH, s.minH(9), s.itemsCenter, s.justifyBetween, s.gapPx(8),
    s.pxPx(11), s.py(0), s.border, s.borderColor(c.transparent), s.roundedPx(8),
    s.bg(c.transparent), s.color(c.var(ink)), s.textLeft,
  ]),
  choiceHover: style([s.hover([s.bg(c.var(highest)), s.color(c.var(ink))])]),
  highlightedChoice: style([s.bg(c.var(highest)), s.borderColor(c.var(primary))]),
  selectedChoice: style([s.bg(c.var(primaryContainer)), s.color(c.var(onPrimaryContainer))]),
  disabledChoice: style([s.hover([s.bg(c.transparent), s.color(c.var(ink))])]),
  note,
  mutedNote: merge(note, style([s.color(c.var(muted))])),
  empty: style([s.pyPx(10), s.pxPx(12), s.textPx(13), s.color(c.var(muted))]),
  comboField: style([s.flex1, s.wAuto]),
  preview: style([s.overflowAuto, s.pPx(12), s.roundedPx(10), s.bg(c.var(high)), s.color(c.var(ink)), s.textPx(12), s.leadingNormal]),
  previewLine: style([s.m(0)]),
  treeIndent: (level: number) => style([s.plPx(11 + (level - 1) * 18)]),
  tokenEditor: merge(panel, style([s.flex, s.flexWrap, s.gapPx(6), s.pPx(6)])),
  tokenRun: style([s.flex, s.itemsCenter, s.flexAuto, s.wPx(160), s.minW(0), s.gapPx(6)]),
  tokenField: style([s.flex1]),
  token: style([s.shrink0, s.bg(c.var(primaryContainer)), s.color(c.var(onPrimaryContainer))]),
}
