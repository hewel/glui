import { colorVar, resolve, style, type ResolvedStyle } from "lusx-ts"
import * as c from "lusx-ts/c"
import * as s from "lusx-ts/s"

const ink = colorVar("--fixture-ink")
const surface = colorVar("--fixture-surface")
const border = colorVar("--fixture-border")
const accent = colorVar("--fixture-accent")
const selected = colorVar("--fixture-selected")

export type StaticStyle = "root" | "title" | "button" | "trigger" | "controls" | "panel" | "samples" | "row"

// Explicit, final combinations for immutable bindings. The build assigns IDs
// from resolve() output, not from the atomic rules or their order in the CSS.
export function resolveStaticStyles(): Record<StaticStyle, ResolvedStyle> {
  const button = style([
    s.inlineFlex, s.itemsCenter, s.gap(3), s.minH(10), s.px(3), s.py(2),
    s.roundedLg, s.border, s.borderColor(c.var(border)), s.bg(c.var(surface)),
    s.color(c.var(ink)), s.textSm, s.fontMedium, s.cursorPointer,
    s.hover([s.borderColor(c.var(accent))])
  ])

  return {
    root: resolve(style([
      s.maxWPx(480), s.m(4), s.p(4), s.roundedXl, s.border,
      s.borderColor(c.var(border)), s.bg(c.var(surface)), s.color(c.var(ink)),
      s.setColor(ink, c.hex("#172b42")), s.setColor(surface, c.hex("#f4f8fc")),
      s.setColor(border, c.hex("#90a7c0")), s.setColor(accent, c.hex("#2455a4")),
      s.setColor(selected, c.hex("#dceafd")),
      s.data("theme", "dark", [
        s.setColor(ink, c.hex("#e4edf8")), s.setColor(surface, c.hex("#17283b")),
        s.setColor(border, c.hex("#5f7895")), s.setColor(accent, c.hex("#a8caff")),
        s.setColor(selected, c.hex("#233d5b"))
      ])
    ])),
    title: resolve(style([s.m(0), s.mb(3), s.textXl, s.fontSemibold])),
    button: resolve(button),
    trigger: resolve(button, style([
      s.flex, s.boxBorder, s.wFull, s.justifyBetween, s.px(4), s.py(3), s.selectNone,
      s.ariaExpanded([s.borderColor(c.var(accent))]),
      s.data("state", "open", [s.bg(c.var(selected))])
    ])),
    controls: resolve(style([s.flex, s.flexWrap, s.gap(2), s.mt(4)])),
    panel: resolve(style([
      s.mt(3), s.p(3), s.roundedLg, s.border, s.borderColor(c.var(border)),
      s.bg(c.var(surface)), s.textSm
    ])),
    samples: resolve(style([s.flex, s.flexWrap, s.gap(2), s.m(0), s.mt(3), s.p(0)])),
    row: resolve(style([
      s.block, s.px(2), s.py(1), s.roundedMd, s.border, s.borderColor(c.var(border)),
      s.bg(c.var(surface)), s.color(c.var(ink)), s.textXs, s.fontMedium
    ]))
  }
}

const probe = style([
  s.boxBorder, s.maxWFull, s.pPx(12), s.border, s.borderColor(c.var(border)),
  s.roundedMd, s.bg(c.var(selected)), s.color(c.var(ink)), s.textSm
])
const roomier = style([s.pPx(20)])
const unpadded = style([s.unsetP])
const fixedWidth = style([s.wPx(192)])

export function probeAttrs(width: number | undefined, padding: "base" | "local" | "unset", emphasis: boolean) {
  const { className, vars } = resolve(
    probe,
    padding === "local" ? roomier : padding === "unset" ? unpadded : undefined,
    width === undefined ? fixedWidth : style([s.wPx(width)])
  )
  const classValue = emphasis ? `${className} fixture-emphasis` : className
  const attributes: Record<string, string> = { class: classValue }
  // Effect compares attributes by name against the previous view, including
  // removing a variable when it no longer appears in resolve() output.
  for (const [name, value] of vars) attributes[name] = value
  return attributes
}
