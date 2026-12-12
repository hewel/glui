import { merge, style } from "lusx-ts"
import * as s from "lusx-ts/s"
import * as c from "lusx-ts/c"
import { container, error, high, highest, ink, line, muted, onPrimaryContainer, primaryContainer } from "../theme.ts"

const panelSurface = style([
  s.color(c.var(ink)), s.bg(c.var(container)), s.border, s.borderColor(c.var(line)), s.shadowLg,
])
const panel = merge(panelSurface, style([s.roundedPx(22), s.pPx(14)]))
const modal = style([s.relative, s.wFull, s.overflowAuto])
const layer = style([s.absolute, s.inset(0), s.z(3), s.flex, s.flexCol, s.itemsCenter, s.justifyCenter, s.pPx(10)])
const anchored = style([s.absolute, s.top(0), s.left(0), s.z(2)])
const flyout = merge(anchored, style([s.wFull, s.maxWPx(298)]))
const menuPanel = merge(panelSurface, style([s.roundedPx(16), s.p(2)]))
const list = style([s.m(0), s.p(0)])
const pressed = style([s.bg(c.var(primaryContainer)), s.color(c.var(onPrimaryContainer))])

export const overlaysStyles = {
  pane: style([s.relative, s.minH(67)]),
  heading: style([s.color(c.var(ink)), s.textPx(16), s.fontSemibold, s.leadingTight]),
  lead: style([s.flex, s.flexCol, s.gap(1)]),
  copy: style([s.color(c.var(muted)), s.textPx(14), s.leadingNormal]),
  error: style([s.color(c.var(error)), s.textPx(13)]),
  label: style([s.textPx(13), s.fontSemibold]),
  actions: style([s.flex, s.justifyEnd, s.flexWrap, s.gap(2)]),
  layer,
  edgeLayer: merge(layer, style([s.flexRow, s.justifyEnd, s.itemsStretch, s.p(0)])),
  scrim: style([s.absolute, s.inset(0), s.roundedPx(14), s.bg(c.black), s.opacity(55)]),
  modal: merge(panel, modal, style([s.maxWPx(360)])),
  drawer: merge(panelSurface, modal, style([
    s.wPct(85), s.maxWPx(268), s.pPx(14), s.roundedTlPx(22), s.roundedBlPx(22),
  ])),
  anchor: style([s.relative]),
  hoverFlyout: merge(flyout, style([s.pt(1)])),
  hoverCard: panel,
  popover: merge(panel, flyout, style([s.mt(1)])),
  tooltip: style([
    s.py(2), s.pxPx(10), s.textPx(13), s.leadingNormal, s.bg(c.var(highest)), s.color(c.var(ink)), s.roundedPx(8),
  ]),
  list,
  fileRow: style([
    s.flex, s.itemsCenter, s.justifyBetween, s.gap(2), s.minH(9), s.border0, s.borderB, s.borderColor(c.var(line)), s.py(1),
  ]),
  meta: style([s.color(c.var(muted)), s.textPx(12)]),
  tableName: style([s.flex1]),
  tableCell: style([s.wPx(84)]),
  tiles: merge(list, style([s.flex, s.flexWrap, s.gap(2)])),
  tile: style([
    s.flex, s.flexCol, s.flex1, s.minW(23), s.gap(1), s.minH(15), s.pPx(10), s.bg(c.var(high)), s.roundedPx(14),
  ]),
  bar: style([s.flex, s.gap(1), s.p(1), s.roundedPx(10), s.bg(c.var(high))]),
  menu: merge(menuPanel, anchored, style([s.mt(1), s.wPx(156)])),
  navLinks: merge(menuPanel, flyout, style([s.m(0), s.mt(1)])),
  navItem: style([s.block]),
  menuButton: style([s.wFull, s.justifyStart, s.roundedPx(8), s.textLeft]),
  pressed,
  selected: merge(pressed, style([
    s.hover([s.bg(c.var(primaryContainer)), s.color(c.var(onPrimaryContainer))]),
    s.active([s.bg(c.var(primaryContainer)), s.color(c.var(onPrimaryContainer))]),
  ])),
  page: style([s.flex, s.flexCol, s.gapPx(6), s.py(3), s.border0, s.borderT, s.borderColor(c.var(line))]),
  sign: style([s.flex, s.flexCol, s.justifyCenter, s.gap(1), s.minH(28), s.p(3), s.roundedPx(14), s.bg(c.var(high))]),
  signTitle: (px: number) => style([s.textPx(px), s.fontSemibold, s.leadingTight]),
  toast: merge(menuPanel, style([
    s.absolute, s.right(0), s.bottom(0), s.z(2), s.flex, s.flexCol, s.gap(2), s.maxWFull, s.p(3),
  ])),
}
