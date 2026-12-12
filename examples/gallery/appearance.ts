import { attrs, merge, style, type LusxAttrs, type Style, type StyleInput } from "lusx-ts"
import * as c from "lusx-ts/c"
import * as s from "lusx-ts/s"
import { common, high, ink, muted, line, outline, primary, primaryContainer, onPrimaryContainer, surface, container } from "./theme.ts"
import { parts } from "./editor.styles.ts"

export { common, parts }
export { editor, barClass, chipAttrs, posterAttrs } from "./editor.styles.ts"
export { collectionsStyles } from "./demos/collections.styles.ts"
export { datesStyles } from "./demos/dates.styles.ts"
export { fieldsStyles } from "./demos/fields.styles.ts"
export { overlaysStyles } from "./demos/overlays.styles.ts"
export { spatialStyles } from "./demos/spatial.styles.ts"

// A mounted example can render hundreds of cells. Project a static recipe once
// per base, without retaining dynamic values across edits or example changes.
function projection(base: Style) {
  const initial = attrs(base)
  const cache = new WeakMap<Style, LusxAttrs>()
  return (sx?: StyleInput) => {
    if (!sx) return initial
    if (Array.isArray(sx)) return attrs(base, sx)
    const recipe = sx as Style
    let result = cache.get(recipe)
    if (!result) {
      result = attrs(base, recipe)
      cache.set(recipe, result)
    }
    return result
  }
}
const box = projection(common.box)
const button = projection(common.button)
const input = projection(common.field)
const check = projection(common.check)
const radio = projection(common.radio)
const block = projection(common.reset)
const heading = projection(common.heading)
export function project(tag: string, type: unknown, sx?: StyleInput) {
  switch (tag) {
    case "button": return button(sx)
    case "textarea": return input(sx)
    case "input": return type === "checkbox" ? check(sx) : type === "radio" ? radio(sx) : input(sx)
    case "h1": case "h2": return heading(sx)
    case "p": case "pre": case "h3": case "ul": case "ol": return block(sx)
    default: return sx ? box(sx) : undefined
  }
}

const column = style([s.flex, s.flexCol])
const between = style([s.flex, s.itemsCenter, s.justifyBetween, s.gapPx(8)])
const subdued = style([s.color(c.var(muted))])
const readout = merge(subdued, style([s.textPx(12)]))
export const shell = {
  layout: style([s.flex, s.hFull, s.media("(max-width: 720px)", [s.flexCol, s.hAuto])]),
  rail: merge(column, style([
    s.wPx(216), s.flexNone, s.pPx(14), s.bg(c.var(surface)),
    s.media("(max-width: 720px)", [s.wFull, s.pxPx(16), s.pbPx(10)]),
  ])),
  railHeading: merge(between, style([s.mtPx(2), s.pxPx(6), s.mbPx(12)])),
  title: style([s.textPx(16)]), readout,
  search: style([s.hPx(46), s.shrink0, s.roundedPx(14), s.bg(c.var(container)), s.borderColor(c.var(line))]),
  list: style([
    s.flex1, s.minH(0), s.overflowYAuto, s.mtPx(12),
    s.media("(max-width: 720px)", [s.flexNone, s.hPx(144), s.grid, s.gridCols(2), s.mtPx(10)]),
  ]),
  link: merge(between, style([
    s.wFull, s.hPx(46), s.roundedFull, s.gapPx(4), s.pxPx(12), s.textLeft, s.fontMedium,
    s.bg(c.transparent), s.color(c.var(ink)),
    s.aria("current", "true", [s.bg(c.var(primaryContainer)), s.color(c.var(onPrimaryContainer)), s.fontSemibold]),
  ])),
  description: merge(subdued, style([s.textPx(11), s.textRight, s.leadingTight])),
  empty: merge(column, subdued, style([s.flex1, s.itemsCenter, s.pyPx(64), s.gapPx(16)])),
  preview: merge(column, style([
    s.flex1, s.minW(0), s.maxWPx(760), s.mxAuto, s.overflowYAuto, s.pxPx(34), s.ptPx(30), s.pbPx(24),
    s.media("(max-width: 880px)", [s.pPx(22)]),
    s.media("(max-width: 720px)", [s.flexNone, s.wFull, s.pPx(16), s.overflowVisible]),
  ])),
  heading: merge(between, style([s.shrink0])),
  summary: merge(subdued, style([s.mtPx(4)])),
  stage: style([
    s.relative, s.grow, s.shrink0, s.mxAuto, s.wFull, s.maxWPx(560), s.my(7),
    s.media("(max-width: 720px)", [s.my(5)]),
  ]),
  nav: merge(between, style([s.shrink0, s.border0, s.borderT, s.borderColor(c.var(line)), s.ptPx(14)])),
}

const sample = style([s.textPx(22), s.leadingTight, s.pPx(22), s.roundedPx(14), s.bg(c.var(high))])
export const controlsStyles = {
  disclosures: merge(column, style([s.gapPx(4)])),
  disclosure: style([s.roundedPx(10), s.overflowHidden, s.bg(c.var(high))]),
  first: style([s.roundedTlPx(16), s.roundedTrPx(16)]), last: style([s.roundedBlPx(16), s.roundedBrPx(16)]),
  trigger: merge(between, style([
    s.wFull, s.hPx(52), s.pxPx(16), s.bg(c.transparent), s.color(c.var(ink)), s.textPx(14),
    s.ariaExpanded([s.color(c.var(primary))]),
  ])),
  panel: merge(subdued, style([s.pxPx(16), s.pbPx(16)])),
  avatar: style([
    s.flex, s.itemsCenter, s.justifyCenter, s.bg(c.var(primaryContainer)), s.color(c.var(onPrimaryContainer)),
    s.roundedFull, s.size(13), s.fontSemibold, s.data("large", "true", [s.size(24), s.textPx(24)]),
  ]),
  gauge: merge(parts.progress, style([s.mtPx(12)])),
  slide: (hex: string) => style([s.pPx(24), s.roundedPx(16), s.color(c.white), s.bg(c.hex(hex))]),
  bars: merge(parts.bars, style([s.hPx(146), s.mbPx(24)])),
  chip: (hex: string) => style([s.wPx(28), s.hPx(28), s.roundedPx(5), s.bg(c.hex(hex))]),
  file: style([s.pxPx(14), s.pyPx(12), s.border0, s.borderB, s.borderColor(c.var(line))]),
  compact: style([s.pyPx(6)]), roomy: style([s.pyPx(20)]),
  segment: merge(parts.item, style([s.bg(c.transparent)])),
  alignment: merge(sample, style([s.textLeft, s.data("align", "center", [s.textCenter]), s.data("align", "right", [s.textRight])])),
  separated: merge(column, style([
    s.gapPx(16), s.itemsCenter, s.pPx(18), s.bg(c.var(high)), s.roundedPx(14),
    s.data("vertical", "true", [s.flexRow, s.justifyCenter]),
  ])),
  separator: style([s.hPx(1), s.wFull, s.bg(c.var(outline)), s.aria("orientation", "vertical", [s.wPx(1), s.hPx(32)])]),
  toggle: merge(parts.row, style([s.hPx(50), s.bg(c.var(high)), s.color(c.var(ink))])),
  tabs: style([s.flex]),
  timelineRow: style([s.flex, s.itemsCenter, s.gapPx(12), s.pyPx(6)]),
  dot: style([s.size(2), s.roundedFull, s.bg(c.var(outline))]),
  done: style([s.bg(c.var(primary))]),
  event: style([s.flex1, s.textLeft]),
  sample, bold: style([s.fontBold]), normal: style([s.fontNormal]), underline: style([s.underline]),
}
