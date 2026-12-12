import * as Schema from "effect/Schema"
import * as Component from "../../../../ui/packages/ui/src/Component.ts"
import * as Renderer from "../../../../ui/packages/ui/src/Renderer.ts"
import * as UiSchema from "../../../../ui/packages/ui/src/UiSchema.ts"
import type * as View from "../../../../ui/packages/ui/src/View.ts"
import { blitz, start } from "../../adapters/effect.ts"
import { alignments, inks, matching, patterns, sizes, tabs } from "./samples.ts"

const Ink = Schema.Struct({ name: Schema.String, hex: Schema.String })
const Tab = Schema.Literals(["controls", "colors", "type"])
const Switch = Schema.Literals(["dark", "expanded", "inverted", "reversed", "bold"])
const Model = Schema.Struct({
  tab: Tab, dark: Schema.Boolean,
  pattern: Schema.Number, count: Schema.Number, rounded: Schema.Boolean,
  expanded: Schema.Boolean, inverted: Schema.Boolean,
  ink: Ink, query: Schema.String, searchFocus: Schema.Number, reversed: Schema.Boolean, scrolled: Schema.Boolean,
  title: Schema.String, size: Schema.Number, align: Schema.String, bold: Schema.Boolean
})
const Msg = UiSchema.TaggedEnum({
  Navigate: { tab: Tab }, Toggle: { field: Switch }, Pattern: { index: Schema.Number },
  Step: { delta: Schema.Number }, Round: { checked: Schema.Boolean }, Pick: { ink: Ink },
  Search: { query: Schema.String }, Clear: {},
  Scroll: { scrolled: Schema.Boolean }, Edit: { title: Schema.String },
  Size: { size: Schema.Number }, Align: { align: Schema.String }, Reset: {}
})

type State = typeof Model.Type
type Message = typeof Msg.Type
type H = View.WithTags<Message, unknown, NonNullable<typeof blitz.Elements>>

const initial: State = {
  tab: "controls", dark: false,
  pattern: 0, count: 20, rounded: true, expanded: false, inverted: false,
  ink: inks[0], query: "", searchFocus: 0, reversed: false, scrolled: false,
  title: "潮汐 Tides", size: 48, align: "left", bold: true
}

function update(model: State, msg: Message): State {
  switch (msg._tag) {
    case "Navigate": return msg.tab === model.tab ? model : { ...model, tab: msg.tab, searchFocus: 0, scrolled: false }
    case "Toggle": return { ...model, [msg.field]: !model[msg.field] }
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
    .attrs({ class: "toggle", role: "switch", "aria-checked": String(model[field]) })
    .children(h.el("span", label), h.el("span", h.el("span").attr("class", "knob"))
      .attrs({ class: "track", "aria-hidden": "true" }))
}

function choice(h: H, id: string, label: string, active: boolean, message: Message) {
  return button(h, id, message).attr("aria-pressed", String(active)).children(label)
}

function segments(h: H, label: string, choices: View.Children<Message, never>) {
  return h.el("div",
    h.el("div", label).attr("class", "label"),
    h.el("div", choices).attrs({ class: "segments", role: "group", "aria-label": label })
  ).attr("class", "field")
}

function poster(h: H, m: State) {
  const [pattern, name] = patterns[m.pattern]
  return h.el("section").attrs({
    id: "poster", "aria-label": "海报预览", style: `--ink:${m.ink.hex}`, "data-inverted": String(m.inverted)
  }).children(
    h.el("div", m.title).attrs({
      id: "caption", "data-align": m.align, style: `font-size:${m.size}px;font-weight:${m.bold ? 700 : 400}`
    }),
    h.el("div", Array.from({ length: m.count }, () => h.el("span").attr("class", "bar"))).attrs({
      id: "bars", "data-pattern": pattern, "data-round": String(m.rounded), "aria-hidden": "true"
    }),
    h.el("div",
      h.el("span", `${name} / ${m.count}`).attr("id", "spec"),
      h.el("span", `${m.ink.name}  ${m.ink.hex}`).attr("id", "ink")
    ).attr("class", "legend")
  )
}

function controls(h: H, m: State) {
  return h.el("div").children(
    segments(h, "图案", patterns.map(([id, label], index) =>
      h.label(
        h.input.attrs({ id, name: "pattern", type: "radio" }).value(id).checked(m.pattern === index)
          .on("change", ({ checked }) => checked ? Msg.Pattern({ index }) : undefined),
        h.span(label)
      ).attr("data-selected", String(m.pattern === index)))),
    h.el("div",
      h.el("div",
        h.el("span", "条数").attr("class", "label"),
        h.el("div",
          button(h, "less", Msg.Step({ delta: -4 }))
            .attrs({ "aria-label": "减少条数", disabled: m.count === 4 ? "" : undefined }).children("−"),
          h.el("span", String(m.count)).attr("id", "count"),
          button(h, "more", Msg.Step({ delta: 4 }))
            .attrs({ "aria-label": "增加条数", disabled: m.count === 32 ? "" : undefined }).children("+")
        ).attr("class", "stepper")
      ).attr("class", "row"),
      h.el("div", h.el("div").attrs({ class: "fill", style: `width:${m.count / 32 * 100}%` })).attrs({
        id: "progress", role: "progressbar", "aria-label": "条数", "aria-valuenow": String(m.count),
        "aria-valuemin": "0", "aria-valuemax": "32"
      })
    ).attr("class", "field"),
    h.label(
      h.span("圆角端点"),
      h.input.attrs({ id: "round", type: "checkbox", "aria-checked": String(m.rounded) })
        .checked(m.rounded)
        .on("change", ({ checked }) => Msg.Round({ checked }))
    ).attr("class", "toggle"),
    button(h, "options", Msg.Toggle({ field: "expanded" }))
      .attrs({ class: "row", "aria-expanded": String(m.expanded), "aria-controls": "advanced" })
      .children(h.el("span", "更多选项"), h.el("span", m.expanded ? "收起" : "展开").attr("class", "action")),
    m.expanded && h.el("div", toggle(h, "invert", "反转配色", m, "inverted")).attr("id", "advanced")
  )
}

function colors(h: H, m: State) {
  const rows = matching(m.query, m.reversed)
  return h.el("div").children(
    h.el("div",
      h.el("label", "按名称或色值筛选").attrs({ class: "label", for: "search" }),
      h.el("div",
        h.input.attrs({
          id: "search", type: "text", placeholder: "颜色名称或十六进制色值",
          "blitz:focus": m.searchFocus ? String(m.searchFocus) : undefined
        }).value(m.query)
          .on("input", (query) => Msg.Search({ query }))
          .on("keydown", ({ key, isComposing }) => {
            if (key === "Escape" && !isComposing && m.query) return Msg.Search({ query: "" })
          }, { preventDefault: true }),
        button(h, "clear", Msg.Clear()).attrs({ class: "secondary", disabled: m.query ? undefined : "" })
          .children("清空")
      ).attr("class", "row")
    ).attr("class", "field"),
    h.el("div",
      h.el("span", `共 ${rows.length} 色${m.scrolled ? " · 已滚动" : ""}`).attr("id", "results"),
      button(h, "reverse", Msg.Toggle({ field: "reversed" }))
        .attrs({ class: "action", disabled: rows.length < 2 ? "" : undefined }).children("反转顺序")
    ).attr("class", "row"),
    h.div.attrs({ id: "palette", "blitz:scroll-reset": m.query })
      .on("scroll", ({ top }) => Msg.Scroll({ scrolled: top > 0 }))
      .children(rows.length ? rows.map((ink) => {
        const selected = ink.hex === m.ink.hex
        return button(h, `ink-${ink.hex.slice(1)}`, Msg.Pick({ ink })).key(ink.hex)
          .attrs({ class: "swatch", "aria-pressed": String(selected) })
          .children(
            h.el("span").attrs({ class: "chip", style: `background:${ink.hex}` }),
            h.el("span", ink.name).attr("class", "name"),
            h.el("span", ink.hex).attr("class", "hex"),
            selected && h.el("span", "已选").attr("class", "picked")
          )
      }) : h.el("p", "没有匹配的颜色，请更换关键词。").attr("id", "empty"))
  )
}

function typography(h: H, m: State) {
  return h.el("div").children(
    h.el("div",
      h.el("label", "海报标题").attrs({ class: "label", for: "title" }),
      h.input.attrs({ id: "title", type: "text", placeholder: "输入标题" })
        .value(m.title)
        .on("input", (title) => Msg.Edit({ title }))
    ).attr("class", "field"),
    segments(h, "字号", sizes.map((size) => choice(h, `size-${size}`, `${size} px`, m.size === size, Msg.Size({ size })))),
    segments(h, "对齐方式", alignments.map(([id, label]) => choice(h, id, label, m.align === id, Msg.Align({ align: id })))),
    toggle(h, "bold", "粗体", m, "bold")
  )
}

const panels = { controls, colors, type: typography }
const Gallery = Component.define({ name: "Gallery", elements: blitz, model: Model, message: Msg }).make({
  init: () => initial,
  update: ({ model }, msg) => update(model, msg),
  view: (h, m) => h.el("main").attrs({ id: "gallery", "data-theme": m.dark ? "dark" : "light" }).children(
    h.el("header",
      h.el("div", h.el("h1", "Ibex Gallery"), h.el("span", "Effect UI").attr("class", "engine")).attr("class", "brand"),
      h.el("div",
        toggle(h, "theme", "深色模式", m, "dark"),
        button(h, "reset", Msg.Reset()).attr("class", "secondary").children("全部重置")
      ).attr("class", "tools")
    ).attr("class", "top"),
    h.el("div", poster(h, m), h.el("section",
      h.el("nav", tabs.map(([tab, label]) => choice(h, tab, label, m.tab === tab, Msg.Navigate({ tab }))))
        .attrs({ class: "tabs", "aria-label": "示例分类" }),
      panels[m.tab](h, m).key(m.tab).attr("class", "panel")
    ).attrs({ class: "editor", "aria-label": "组件示例" })).attr("class", "workspace")
  )
})

start((root) => Renderer.mount(Gallery, {}, root))
