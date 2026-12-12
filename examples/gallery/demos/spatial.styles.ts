import { merge, style } from "lusx-ts"
import * as s from "lusx-ts/s"
import * as c from "lusx-ts/c"
import { container, error, high, highest, ink, line, muted, onPrimaryContainer, outline, primary, primaryContainer, surface } from "../theme.ts"

// The ring is painted inside the target without changing hit-test coordinates.
const focusRing = style([
  s.focusVisible([s.after([
    s.content(""), s.absolute, s.inset(0), s.z(1), s.pointerEventsNone, s.roundedPx(6),
    s.border2, s.borderColor(c.var(primary)),
  ])]),
])
const card = style([s.roundedPx(14), s.bg(c.var(container))])
const meter = style([s.flex, s.itemsCenter, s.gapPx(4)])
// Lusx pixel utilities take integers. Snap both edges so adjacent pieces still meet.
const rect = (left: number, top: number, width: number, height: number) => style([
  s.absolute, s.leftPx(Math.round(left)), s.topPx(Math.round(top)),
  s.wPx(Math.round(left + width) - Math.round(left)), s.hPx(Math.round(top + height) - Math.round(top)),
  s.pointerEventsNone,
])
const rail = (compact: boolean) => style([s.topPx(compact ? 8 : 7), s.hPx(compact ? 8 : 10)])
const railSegment = style([s.absolute, s.roundedFull, s.pointerEventsNone])
const readout = style([s.textPx(12), s.color(c.var(muted))])

export const spatialStyles = {
  slider: (width: number) => merge(focusRing, style([
    s.relative, s.flexNone, s.wPx(width), s.hPx(24), s.roundedPx(6), s.cursorPointer, s.selectNone,
  ])),
  sliderFill: (width: number, compact: boolean) => merge(railSegment, rail(compact), style([
    s.left(0), s.wPx(Math.round(width)), s.bg(c.var(primary)),
  ])),
  sliderTrack: (left: number, compact: boolean) => merge(railSegment, rail(compact), style([
    s.leftPx(Math.round(left)), s.right(0), s.bg(c.var(highest)),
  ])),
  sliderHandle: (left: number) => merge(railSegment, style([
    s.leftPx(Math.round(left)), s.topPx(2), s.wPx(4), s.hPx(20), s.bg(c.var(primary)),
  ])),
  sliderDragging: style([s.topPx(1), s.wPx(2), s.hPx(22)]),
  sliderStop: (compact: boolean) => style([
    s.absolute, s.rightPx(3), s.topPx(compact ? 2 : 3), s.size(1), s.roundedFull, s.bg(c.var(primary)), s.pointerEventsNone,
  ]),

  inkProof: (hex: string, darkText: boolean) => style([
    s.minH(19), s.flex, s.itemsEnd, s.justifyBetween, s.gapPx(12), s.pPx(11), s.roundedPx(14),
    s.border, s.borderColor(c.var(line)), s.bg(c.hex(hex)), s.color(darkText ? c.black : c.white),
  ]),
  inkTitle: style([s.textPx(22), s.trackingTight]),
  inkCode: style([s.textPx(12)]),
  inkSwatch: (hex: string) => style([
    s.relative, s.wPx(34), s.hPx(34), s.p(0), s.border, s.borderColor(c.var(line)), s.bg(c.hex(hex)),
    s.hover([s.bg(c.hex(hex)), s.borderColor(c.var(ink))]),
    s.aria("pressed", "true", [s.bg(c.hex(hex))]),
    s.focusVisible([s.borderColor(c.var(ink))]),
  ]),
  inkSelected: style([s.border2, s.borderColor(c.var(primary))]),
  inkInput: style([s.wPx(112), s.aria("invalid", "true", [s.borderColor(c.var(error))])]),
  inkChannels: style([s.flex, s.flexCol, s.gapPx(4)]),
  inkChannel: style([s.flexNowrap]),
  inkChannelValue: style([s.wPx(30), s.textRight, s.color(c.var(muted))]),

  cropLayout: style([s.flex, s.itemsStart, s.flexWrap, s.gapPx(14)]),
  cropColumn: style([s.flex, s.flexCol, s.gapPx(6)]),
  readout,
  cropWindow: (width: number, height: number) => style([
    s.relative, s.wPx(width), s.hPx(height), s.overflowHidden, s.roundedPx(6),
    s.before([
      s.content(""), s.absolute, s.inset(0), s.z(1), s.pointerEventsNone, s.roundedPx(6),
      s.border, s.borderColor(c.var(line)),
    ]),
  ]),
  cropSource: merge(focusRing, style([s.cursorPointer, s.selectNone])),
  // Keep the artwork's own inks independent of the gallery theme.
  poster: style([s.overflowHidden, s.bg(c.hex("#171832")), s.color(c.hex("#ffc393"))]),
  posterType: (left: number, top: number, fontSize: number) => style([
    s.absolute, s.leftPx(Math.round(left)), s.topPx(Math.round(top)), s.wMax, s.fontBold, s.leadingNone,
    s.trackingTight, s.textPx(Math.round(fontSize)),
  ]),
  posterMeta: style([s.fontMedium, s.trackingNormal]),
  posterAccent: style([s.color(c.hex("#a4e7e3"))]),
  posterRule: style([s.bg(c.current)]),
  posterWave: style([s.bg(c.hex("#a4e7e3"))]),
  rect,
  cropShade: style([s.bg(c.alpha(c.black, 48))]),
  cropFrame: style([s.border, s.borderColor(c.white)]),
  cropGuide: style([s.bg(c.alpha(c.white, 40))]),

  card,
  splitPanel: (height: number) => style([s.hPx(Math.round(height)), s.pyPx(8), s.pxPx(12), s.overflowHidden]),
  splitNote: merge(readout, style([s.leadingTight])),
  splitWave: merge(meter, style([s.hPx(30), s.mtPx(5)])),
  meterBand: (height: number) => style([s.flex1, s.hPct(height), s.roundedPx(2), s.bg(c.var(primary))]),
  splitHandle: (height: number) => merge(focusRing, style([
    s.relative, s.hPx(height), s.flex, s.itemsCenter, s.justifyCenter, s.bg(c.var(high)), s.color(c.var(outline)),
    s.cursorPointer, s.selectNone, s.hover([s.color(c.var(primary))]),
    s.data("dragging", "true", [s.color(c.var(primary))]),
  ])),
  splitGrip: style([s.wPx(32), s.hPx(4), s.roundedFull, s.bg(c.current), s.pointerEventsNone]),

  logHead: style([
    s.flex, s.itemsCenter, s.justifyBetween, s.pyPx(10), s.pxPx(12), s.border0, s.borderB, s.borderColor(c.var(line)),
  ]),
  log: (height: number) => style([
    s.hPx(height), s.overflowYAuto, s.roundedBlPx(14), s.roundedBrPx(14),
    s.focusVisible([s.bg(c.var(high))]),
  ]),
  logRow: (height: number) => style([
    s.hPx(height), s.flex, s.itemsCenter, s.gapPx(14), s.pxPx(12), s.border0, s.borderB, s.borderColor(c.var(line)), s.textPx(13),
  ]),
  logComplete: style([s.bg(c.var(primaryContainer)), s.color(c.var(onPrimaryContainer))]),

  paddedCard: merge(card, style([s.pPx(12)])),
  mixerMeter: merge(meter, style([
    s.hPx(66), s.mtPx(8), s.mbPx(10), s.pxPx(8), s.bg(c.var(surface)), s.roundedPx(8),
  ])),
  mixerValue: style([s.wPx(38), s.textRight]),

  timeline: merge(card, style([s.pPx(10)])),
  timeAxis: style([
    s.flex, s.justifyBetween, s.mrPx(6), s.mbPx(6), s.mlPx(148), s.color(c.var(muted)), s.textPx(11),
  ]),
  timeRow: style([s.flex, s.itemsCenter, s.gapPx(4), s.mtPx(3), s.mbPx(3)]),
  timeToggle: style([s.wPx(46), s.p(0), s.flexNone, s.textPx(12)]),
  timeUngrouped: style([s.mlPx(50)]),
  timeSelect: style([
    s.flex, s.itemsCenter, s.gapPx(4), s.pxPx(6), s.flex1, s.minW(0), s.hPx(34),
    s.bg(c.transparent), s.color(c.var(ink)), s.textPx(13), s.textLeft,
    s.aria("pressed", "true", [s.bg(c.transparent), s.color(c.var(onPrimaryContainer))]),
  ]),
  timeLabel: style([s.flexNone, s.wPx(88), s.truncate]),
  timeNested: style([s.plPx(8)]),
  timeLane: style([s.flex, s.itemsCenter, s.flex1, s.minW(0), s.hPx(14), s.bg(c.var(highest)), s.roundedPx(4)]),
  timeOffset: (start: number) => style([s.flexNone, s.wPct(start)]),
  timeBar: (width: number) => style([s.flexNone, s.wPct(width), s.hPx(8), s.roundedPx(4), s.bg(c.var(outline))]),
  timeBarSelected: style([s.bg(c.var(primary))]),

  reviewPrompt: style([s.mtPx(4), s.mbPx(12), s.color(c.var(muted))]),
  rating: style([s.flex, s.gapPx(4)]),
  ratingItem: style([
    s.flex, s.itemsCenter, s.justifyCenter, s.flexNone, s.wPx(40), s.hPx(40), s.p(0),
    s.bg(c.var(high)), s.color(c.var(outline)),
    s.aria("checked", "true", [s.bg(c.var(primaryContainer))]),
    s.data("filled", "true", [s.color(c.var(primary))]),
    s.hover([s.color(c.var(ink))]),
  ]),
  star: style([s.textPx(23), s.leadingNone, s.pointerEventsNone]),
}
