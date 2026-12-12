import * as Schema from "effect/Schema"
import * as Component from "../../../../ui/packages/ui/src/Component.ts"
import * as Renderer from "../../../../ui/packages/ui/src/Renderer.ts"
import * as UiSchema from "../../../../ui/packages/ui/src/UiSchema.ts"
import type * as View from "../../../../ui/packages/ui/src/View.ts"
import { blitz, start } from "../../adapters/effect.ts"
import { galleryUI } from "./showcase.ts"
import { barClass, chipAttrs, editor as skin, posterAttrs } from "./appearance.ts"
import { alignments, inks, matching, patterns, sizes, tabs } from "./samples.ts"

const Ink = Schema.Struct({ name: Schema.String, hex: Schema.String })
const Tab = Schema.Literals(["controls", "colors", "type"])
const Switch = Schema.Literals(["dark", "expanded", "inverted", "reversed", "bold"])
const Model = Schema.Struct({
  tab: Tab, dark: Schema.Boolean, catalogOpen: Schema.Boolean,
  pattern: Schema.Number, count: Schema.Number, rounded: Schema.Boolean,
  expanded: Schema.Boolean, inverted: Schema.Boolean,
  ink: Ink, query: Schema.String, searchFocus: Schema.Number, reversed: Schema.Boolean, scrolled: Schema.Boolean,
  title: Schema.String, size: Schema.Number, align: Schema.String, bold: Schema.Boolean
})
const Msg = UiSchema.TaggedEnum({
  Navigate: { tab: Tab }, Toggle: { field: Switch }, Pattern: { index: Schema.Number },
  Step: { delta: Schema.Number }, Round: { checked: Schema.Boolean }, Pick: { ink: Ink },
  Search: { query: Schema.String }, Clear: {},
  Catalog: {},
  Scroll: { scrolled: Schema.Boolean }, Edit: { title: Schema.String },
  Size: { size: Schema.Number }, Align: { align: Schema.String }, Reset: {}
})

type State = typeof Model.Type
type Message = typeof Msg.Type
type H = View.WithTags<Message, unknown, NonNullable<typeof blitz.Elements>>

const initial: State = {
  tab: "controls", dark: true, catalogOpen: false,
  pattern: 0, count: 20, rounded: true, expanded: false, inverted: false,
  ink: inks[0], query: "", searchFocus: 0, reversed: false, scrolled: false,
  title: "潮汐 Tides", size: 48, align: "left", bold: true
}

function update(model: State, msg: Message): State {
  switch (msg._tag) {
    case "Navigate": return msg.tab === model.tab ? model : { ...model, tab: msg.tab, searchFocus: 0, scrolled: false }
    case "Toggle": return { ...model, [msg.field]: !model[msg.field] }
    case "Catalog": return { ...model, catalogOpen: !model.catalogOpen, searchFocus: 0, scrolled: false }
    case "Pattern": return { ...model, pattern: msg.index }
    case "Step": return { ...model, count: Math.max(4, Math.min(32, model.count + msg.delta)) }
    case "Round": return { ...model, rounded: msg.checked }
    case "Pick": return { ...model, ink: msg.ink }
    case "Search": return msg.query === model.query ? model : { ...model, query: msg.query, scrolled: false }
    case "Clear": return { ...model, query: "", scrolled: false, searchFocus: model.searchFocus + 1 }
    case "Scroll": return msg.scrolled === model.scrolled ? model : { ...model, scrolled: msg.scrolled }
    case "Edit": return { ...model, title: msg.title }
    case "Size": return { ...model, size: msg.size }
    case "Align": return { ...model, align: msg.align }
    case "Reset": return initial
  }
}

function button(h: H, id: string, message: Message) {
  return h.button.attrs({ id, type: "button" }).on("click", message)
}

function toggle(h: H, id: string, label: string, model: State, field: typeof Switch.Type) {
  return button(h, id, Msg.Toggle({ field }))
    .attrs({ class: id === "bold" ? skin.option : skin.toggle, "ui:root": "switch", "ui:value": String(model[field]) })
    .children(h.el("span", label), h.el("span", h.el("span").attrs({ class: model[field] ? skin.knobOn : skin.knob, "ui:slot": "thumb" }))
      .attrs({ class: model[field] ? skin.trackOn : skin.track, "aria-hidden": "true" }))
}

function segments(h: H, label: string, choices: View.Children<Message, never>, value?: string) {
  const group = value === undefined ? { role: "group" } : { "ui:root": "segmented-control", "ui:value": value }
  return h.el("div",
    h.el("div", label).attr("class", skin.label),
    h.el("div", choices).attrs({ class: skin.segments, "aria-label": label, ...group })
  ).attr("class", skin.field)
}

function poster(h: H, m: State) {
  const [pattern, name] = patterns[m.pattern]
  return h.el("section").attrs({
    id: "poster", "aria-label": "海报预览", ...posterAttrs(m.ink.hex), "data-inverted": String(m.inverted)
  }).children(
    h.el("div", m.title).attrs({
      id: "caption", "data-align": m.align, class: skin.caption, "data-size": String(m.size), "data-bold": String(m.bold)
    }),
    h.el("div", Array.from({ length: m.count }, (_, i) => h.el("span").attr("class", barClass(pattern, i)))).attrs({
      id: "bars", class: skin.bars, "data-pattern": pattern, "data-round": String(m.rounded), "aria-hidden": "true"
    }),
    h.el("div",
      h.el("span", `${name} / ${m.count}`).attr("id", "spec"),
      h.el("span", `${m.ink.name}  ${m.ink.hex}`).attr("id", "ink")
    ).attr("class", skin.legend)
  )
}

function controls(h: H, m: State) {
  return h.el("div").children(
    segments(h, "图案", patterns.map(([id, label], index) =>
      h.label(
        h.input.attrs({ id, class: skin.radio, name: "pattern", type: "radio" }).value(id).checked(m.pattern === index)
          .on("change", ({ checked }) => checked ? Msg.Pattern({ index }) : undefined),
        h.span(label)
      ).attr("class", skin.pattern).attr("data-selected", String(m.pattern === index)))),
    h.el("div",
      h.el("div",
        h.el("span", "条数").attr("class", skin.countLabel),
        h.el("div",
          button(h, "less", Msg.Step({ delta: -4 }))
            .attrs({ class: skin.step, "aria-label": "减少条数", disabled: m.count === 4 ? "" : undefined }).children("−"),
          h.el("span", String(m.count)).attrs({ id: "count", class: skin.count }),
          button(h, "more", Msg.Step({ delta: 4 }))
            .attrs({ class: skin.step, "aria-label": "增加条数", disabled: m.count === 32 ? "" : undefined }).children("+")
        ).attr("class", skin.stepper)
      ).attr("class", skin.row),
      h.el("div", h.el("div").attrs({ class: skin.fill, "ui:slot": "indicator" })).attrs({
        id: "progress", class: skin.progress, "aria-label": "条数", "ui:root": "progress", "ui:value": String(m.count), "ui:max": "32"
      })
    ).attr("class", skin.field),
    h.label(
      h.span("圆角端点"),
      h.input.attrs({ id: "round", class: skin.checkbox, type: "checkbox", "aria-checked": String(m.rounded) })
        .checked(m.rounded)
        .on("change", ({ checked }) => Msg.Round({ checked }))
    ).attr("class", skin.round),
    h.el("div",
      button(h, "options", Msg.Toggle({ field: "expanded" })).attrs({ class: skin.option, "ui:slot": "trigger" })
        .children(h.el("span", "更多选项"), h.el("span", m.expanded ? "收起" : "展开").attr("class", skin.action)),
      m.expanded && h.el("div", toggle(h, "invert", "反转配色", m, "inverted")).attrs({
        id: "advanced", class: skin.advanced, "ui:slot": "panel"
      })
    ).attrs({ "ui:root": "collapsible", "ui:value": String(m.expanded) })
  )
}

function colors(h: H, m: State) {
  const rows = matching(m.query, m.reversed)
  return h.el("div").children(
    h.el("div",
      h.el("label", "按名称或色值筛选").attrs({ class: skin.label, for: "search" }),
      h.el("div",
        h.input.attrs({
          id: "search", class: skin.search, type: "text", placeholder: "颜色名称或十六进制色值",
          "blitz:focus": m.searchFocus ? String(m.searchFocus) : undefined
        }).value(m.query)
          .on("input", (query) => Msg.Search({ query }))
          .on("keydown", ({ key, isComposing }) => {
            if (key === "Escape" && !isComposing && m.query) return Msg.Search({ query: "" })
          }, { preventDefault: true }),
        button(h, "clear", Msg.Clear()).attrs({ class: skin.clear, disabled: m.query ? undefined : "" })
          .children("清空")
      ).attr("class", skin.row)
    ).attr("class", skin.field),
    h.el("div",
      h.el("span", `共 ${rows.length} 色${m.scrolled ? " · 已滚动" : ""}`).attrs({ id: "results", class: skin.muted }),
      button(h, "reverse", Msg.Toggle({ field: "reversed" }))
        .attrs({ class: skin.reverse, "ui:root": "toggle", "ui:value": String(m.reversed),
          "ui:disabled": String(rows.length < 2) }).children("反转顺序")
    ).attr("class", skin.row),
    h.div.attrs({ id: "palette", class: skin.palette, "blitz:scroll-reset": m.query })
      .on("scroll", ({ top }) => Msg.Scroll({ scrolled: top > 0 }))
      .children(rows.length ? rows.map((ink) => {
        const selected = ink.hex === m.ink.hex
        return button(h, `ink-${ink.hex.slice(1)}`, Msg.Pick({ ink })).key(ink.hex)
          .attrs({ class: skin.swatch, "aria-pressed": String(selected) })
          .children(
            h.el("span").attrs(chipAttrs(ink.hex)),
            h.el("span", ink.name).attr("class", skin.name),
            h.el("span", ink.hex).attr("class", skin.hex),
            selected && h.el("span", "已选").attr("class", skin.picked)
          )
      }) : h.el("p", "没有匹配的颜色，请更换关键词。").attrs({ id: "empty", class: skin.empty }))
  )
}

function typography(h: H, m: State) {
  return h.el("div").children(
    h.el("div",
      h.el("label", "海报标题").attrs({ class: skin.label, for: "title" }),
      h.input.attrs({ id: "title", class: skin.input, type: "text", placeholder: "输入标题" })
        .value(m.title)
        .on("input", (title) => Msg.Edit({ title }))
    ).attr("class", skin.field),
    segments(h, "字号", sizes.map((size) => button(h, `size-${size}`, Msg.Size({ size }))
      .attrs({ class: skin.item, "ui:slot": "item", "ui:value": String(size) }).children(`${size} px`)), String(m.size)),
    segments(h, "对齐方式", alignments.map(([id, label]) => button(h, id, Msg.Align({ align: id }))
      .attrs({ class: skin.item, "ui:slot": "item", "ui:value": id }).children(label)), m.align),
    toggle(h, "bold", "粗体", m, "bold")
  )
}

const panels = { controls, colors, type: typography }
const Gallery = Component.define({ name: "Gallery", elements: blitz, model: Model, message: Msg }).make({
  init: () => ({ ...initial, catalogOpen: true }),
  update: ({ model }, msg) => update(model, msg),
  view: (h, m) => h.el("main").attrs({ id: "gallery", class: skin.root, "data-theme": m.dark ? "dark" : "light" }).children(
    h.el("header",
      h.el("div", h.el("h1", "Ibex Gallery").attr("class", skin.heading), h.el("span", "Effect UI · UI SDK").attr("class", skin.engine)).attr("class", skin.brand),
      h.el("div",
        button(h, "catalog-toggle", Msg.Catalog())
          .attrs({ class: skin.changePage, "ui:root": "button", "aria-expanded": String(m.catalogOpen) })
          .children(m.catalogOpen ? "海报编辑器" : "组件示例"),
        toggle(h, "theme", "深色模式", m, "dark"),
        button(h, "reset", Msg.Reset()).attrs({ class: skin.reset, "ui:root": "button" }).children("全部重置")
      ).attr("class", skin.tools)
    ).attr("class", skin.top),
    m.catalogOpen ? h.section.attrs({ id: "catalog", class: skin.catalog, "gallery:examples": "" })
      .on("keydown", ({ key, isComposing }) => {
        if (key === "Escape" && !isComposing) return Msg.Catalog()
      }, { preventDefault: true }) : h.el("div", poster(h, m), h.el("section",
      h.el("nav", tabs.map(([tab, label]) => button(h, tab, Msg.Navigate({ tab }))
        .attrs({ class: skin.tab, "ui:slot": "tab", "ui:value": tab }).children(label)))
        .attrs({ class: skin.tabs, "aria-label": "示例分类", "ui:slot": "list" }),
      panels[m.tab](h, m).key(m.tab).attrs({
        class: skin.panel, id: `panel-${m.tab}`, "ui:slot": "panel", "ui:value": m.tab
      })
    ).attrs({ class: skin.editor, "aria-label": "组件示例", "ui:root": "tabs", "ui:value": m.tab })).attr("class", skin.workspace)
  )
})

start((root) => Renderer.mount(Gallery, {}, root), blitz, undefined, galleryUI)
