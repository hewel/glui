import { createElement as h, Fragment, useMemo, useState } from "react"
import { start } from "../../adapters/react.js"
import { galleryUI } from "./showcase.ts"
import { barClass, chipAttrs, editor as skin, posterAttrs } from "./appearance.ts"
import { alignments, inks, matching, patterns, sizes, tabs } from "./samples.ts"

const minCount = 4
const maxCount = 32
const countStep = 4
const sizeOptions = sizes.map((size) => [`size-${size}`, `${size} px`, size])
const alignOptions = alignments.map(([id, label]) => [id, label, id])
const initial = {
  tab: "controls", dark: true, pattern: patterns[0], count: 20, round: true,
  expanded: false, inverted: false, query: "", reversed: false, ink: inks[0],
  title: "潮汐 Tides", size: 48, align: "left", bold: true,
}

const unhandled = { handled: false }
const invert = (value) => !value

function Switch({ id, label, checked, click }) {
  return h("button", { id, type: "button", class: id === "bold" ? skin.option : skin.toggle, "ui:root": "switch", "ui:value": String(checked), click },
    h("span", null, label),
    h("span", { class: checked ? skin.trackOn : skin.track, "aria-hidden": "true" }, h("span", { class: checked ? skin.knobOn : skin.knob, "ui:slot": "thumb" })))
}

function Segments({ label, options, value, select }) {
  return h("div", { class: skin.field },
    h("div", { class: skin.label }, label),
    h("div", { class: skin.segments, "aria-label": label, "ui:root": "segmented-control", "ui:value": String(value) },
      options.map(([id, text, item]) => h("button", {
        key: id, id, type: "button", class: skin.item, "ui:slot": "item", "ui:value": String(item), click: () => select(item),
      }, text))))
}

function Poster({ model: { pattern, count, ink, title, size, align, bold, inverted, round } }) {
  return h("section", {
    id: "poster", "aria-label": "海报预览", ...posterAttrs(ink.hex), "data-inverted": String(inverted),
  },
    h("div", { id: "caption", "data-align": align, class: skin.caption, "data-size": String(size), "data-bold": String(bold) }, title),
    h("div", { id: "bars", class: skin.bars, "data-pattern": pattern[0], "data-round": String(round), "aria-hidden": "true" },
      Array.from({ length: count }, (_, index) => h("span", { key: index, class: barClass(pattern[0], index) }))),
    h("div", { class: skin.legend },
      h("span", { id: "spec" }, `${pattern[1]} / ${count}`),
      h("span", { id: "ink" }, `${ink.name}  ${ink.hex}`)))
}

function Controls({ model: { pattern, count, round, expanded, inverted }, change }) {
  function step(delta) {
    change("count", (value) => Math.min(maxCount, Math.max(minCount, value + delta)))
  }

  return h(Fragment, null,
    h("div", { class: skin.field },
      h("div", { class: skin.label }, "图案"),
      h("div", { class: skin.segments, role: "group", "aria-label": "图案" }, patterns.map((item) => {
        const [id, label] = item
        const checked = pattern === item
        return h("label", { key: id, class: skin.pattern, "data-selected": String(checked) },
          h("input", {
            id, class: skin.radio, name: "pattern", type: "radio", value: id, checked,
            change: ({ checked }) => { if (checked) change("pattern", item) },
          }),
          h("span", null, label))
      }))),
    h("div", { class: skin.field },
      h("div", { class: skin.row },
        h("span", { class: skin.countLabel }, "条数"),
        h("div", { class: skin.stepper },
          h("button", {
            id: "less", type: "button", class: skin.step, "aria-label": "减少条数", disabled: count === minCount,
            click: () => step(-countStep),
          }, "−"),
          h("span", { id: "count", class: skin.count }, count),
          h("button", {
            id: "more", type: "button", class: skin.step, "aria-label": "增加条数", disabled: count === maxCount,
            click: () => step(countStep),
          }, "+"))),
      h("div", { id: "progress", class: skin.progress, "aria-label": "条数", "ui:root": "progress", "ui:value": String(count), "ui:max": String(maxCount) },
        h("div", { class: skin.fill, "ui:slot": "indicator" }))),
    h("label", { class: skin.round },
      h("span", null, "圆角端点"),
      h("input", {
        id: "round", class: skin.checkbox, type: "checkbox", checked: round, "aria-checked": String(round),
        change: ({ checked }) => change("round", checked),
      })),
    h("div", { "ui:root": "collapsible", "ui:value": String(expanded) },
      h("button", { id: "options", class: skin.option, type: "button", "ui:slot": "trigger", click: () => change("expanded", invert) },
        h("span", null, "更多选项"), h("span", { class: skin.action }, expanded ? "收起" : "展开")),
      expanded && h("div", { id: "advanced", class: skin.advanced, "ui:slot": "panel" },
        h(Switch, { id: "invert", label: "反转配色", checked: inverted, click: () => change("inverted", invert) }))))
}

function Colors({ model: { query, reversed, ink }, change }) {
  const [scrolled, setScrolled] = useState(false)
  const [searchFocus, setSearchFocus] = useState(0)
  const rows = useMemo(() => matching(query, reversed), [query, reversed])

  function search(next) {
    if (next === query) return
    setScrolled(false)
    change("query", next)
  }

  return h(Fragment, null,
    h("div", { class: skin.field },
      h("label", { class: skin.label, for: "search" }, "按名称或色值筛选"),
      h("div", { class: skin.row },
        h("input", {
          id: "search", class: skin.search, type: "text", placeholder: "颜色名称或十六进制色值", value: query, input: search,
          "blitz:focus": searchFocus ? String(searchFocus) : undefined,
          keydown: {
            preventDefault: true,
            handler({ key, isComposing }) {
              if (key !== "Escape" || isComposing || !query) return unhandled
              search("")
            },
          },
        }),
        h("button", {
          id: "clear", type: "button", class: skin.clear, disabled: !query,
          click: () => {
            search("")
            setSearchFocus((token) => token + 1)
          },
        }, "清空"))),
    h("div", { class: skin.row },
      h("span", { id: "results", class: skin.muted }, `共 ${rows.length} 色${scrolled ? " · 已滚动" : ""}`),
      h("button", {
        id: "reverse", type: "button", class: skin.reverse, "ui:root": "toggle", "ui:value": String(reversed),
        "ui:disabled": String(rows.length < 2), click: () => change("reversed", invert),
      }, "反转顺序")),
    h("div", { id: "palette", class: skin.palette, "blitz:scroll-reset": query, scroll: ({ top }) => setScrolled(top > 0) },
      rows.length ? rows.map((sample) => {
        const selected = sample === ink
        return h("button", {
          key: sample.hex, id: `ink-${sample.hex.slice(1)}`, type: "button", class: skin.swatch,
          "aria-pressed": String(selected), click: () => change("ink", sample),
        },
          h("span", chipAttrs(sample.hex)),
          h("span", { class: skin.name }, sample.name),
          h("span", { class: skin.hex }, sample.hex),
          selected && h("span", { class: skin.picked }, "已选"))
      }) : h("p", { id: "empty", class: skin.empty }, "没有匹配的颜色，请更换关键词。")))
}

function Typography({ model: { title, size, align, bold }, change }) {
  return h(Fragment, null,
    h("div", { class: skin.field },
      h("label", { class: skin.label, for: "title" }, "海报标题"),
      h("input", { id: "title", class: skin.input, type: "text", placeholder: "输入标题", value: title, input: (value) => change("title", value) })),
    h(Segments, { label: "字号", options: sizeOptions, value: size, select: (value) => change("size", value) }),
    h(Segments, { label: "对齐方式", options: alignOptions, value: align, select: (value) => change("align", value) }),
    h(Switch, { id: "bold", label: "粗体", checked: bold, click: () => change("bold", invert) }))
}

const panels = { controls: Controls, colors: Colors, type: Typography }

function Editor({ model, change }) {
  const { tab } = model
  return h("section", { class: skin.editor, "aria-label": "组件示例", "ui:root": "tabs", "ui:value": tab },
    h("nav", { class: skin.tabs, "aria-label": "示例分类", "ui:slot": "list" }, tabs.map(([id, label]) =>
      h("button", { key: id, id, type: "button", class: skin.tab, "ui:slot": "tab", "ui:value": id, click: () => change("tab", id) }, label))),
    h("div", { key: tab, class: skin.panel, id: `panel-${tab}`, "ui:slot": "panel", "ui:value": tab },
      h(panels[tab], { model, change })))
}

function Gallery() {
  const [model, setModel] = useState(initial)
  const [catalogOpen, setCatalogOpen] = useState(true)

  function change(field, update) {
    setModel((current) => {
      const previous = current[field]
      const next = typeof update === "function" ? update(previous) : update
      return next === previous ? current : { ...current, [field]: next }
    })
  }

  function reset() {
    setModel(initial)
    setCatalogOpen(false)
  }

  return h("main", {
    id: "gallery", class: skin.root, "data-theme": model.dark ? "dark" : "light",
    keydown: catalogOpen ? {
      preventDefault: true,
      handler({ key, isComposing }) {
        if (key !== "Escape" || isComposing) return unhandled
        setCatalogOpen(false)
      },
    } : undefined,
  },
    h("header", { class: skin.top },
      h("div", { class: skin.brand }, h("h1", { class: skin.heading }, "Ibex Gallery"), h("span", { class: skin.engine }, "React · UI SDK")),
      h("div", { class: skin.tools },
        h("button", {
          id: "catalog-toggle", class: skin.changePage, type: "button", "ui:root": "button", "aria-expanded": String(catalogOpen),
          click: () => setCatalogOpen(invert),
        }, catalogOpen ? "海报编辑器" : "组件示例"),
        h(Switch, { id: "theme", label: "深色模式", checked: model.dark, click: () => change("dark", invert) }),
        h("button", { id: "reset", type: "button", class: skin.reset, "ui:root": "button", click: reset }, "全部重置"))),
    catalogOpen ? h("section", { id: "catalog", class: skin.catalog, "gallery:examples": "" }) : h("div", { class: skin.workspace },
      h(Poster, { model }),
      h(Editor, { model, change })))
}

start(h(Gallery), galleryUI)
