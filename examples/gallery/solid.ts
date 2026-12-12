import { createMemo, createSignal, mapArray, repeat } from "solid-js"
import { h, start } from "../../adapters/solid.ts"
import { alignments, inks, matching, patterns, sizes, tabs, type Ink } from "./samples.ts"

const initial = {
  tab: "controls" as const,
  dark: false,
  pattern: patterns[0],
  count: 20,
  round: true,
  expanded: false,
  inverted: false,
  query: "",
  reversed: false,
  ink: inks[0],
  title: "潮汐 Tides",
  size: 48 as const,
  align: "left" as const,
  bold: true,
}
const minCount = 4
const maxCount = 32
const countStep = 4

function toggle(id: string, label: string, checked: () => boolean, click: () => void) {
  return h("button", {
    id, type: "button", class: "toggle", role: "switch",
    "aria-checked": () => String(checked()), click,
  }, [
    h("span", null, label),
    h("span", { class: "track", "aria-hidden": "true" }, h("span", { class: "knob" })),
  ])
}

function choice(id: string, label: string, pressed: () => boolean, click: () => void) {
  return h("button", { id, type: "button", "aria-pressed": () => String(pressed()), click }, label)
}

function Gallery() {
  const [tab, setTab] = createSignal<(typeof tabs)[number][0]>(initial.tab)
  const [dark, setDark] = createSignal(initial.dark)
  const [pattern, setPattern] = createSignal<(typeof patterns)[number]>(initial.pattern)
  const [count, setCount] = createSignal(initial.count)
  const [round, setRound] = createSignal(initial.round)
  const [expanded, setExpanded] = createSignal(initial.expanded)
  const [inverted, setInverted] = createSignal(initial.inverted)
  const [query, setQuery] = createSignal(initial.query)
  const [reversed, setReversed] = createSignal(initial.reversed)
  const [ink, setInk] = createSignal(initial.ink)
  const [title, setTitle] = createSignal(initial.title)
  const [size, setSize] = createSignal<(typeof sizes)[number]>(initial.size)
  const [align, setAlign] = createSignal<(typeof alignments)[number][0]>(initial.align)
  const [bold, setBold] = createSignal(initial.bold)

  function reset() {
    setTab(initial.tab)
    setDark(initial.dark)
    setPattern(initial.pattern)
    setCount(initial.count)
    setRound(initial.round)
    setExpanded(initial.expanded)
    setInverted(initial.inverted)
    setQuery(initial.query)
    setReversed(initial.reversed)
    setInk(initial.ink)
    setTitle(initial.title)
    setSize(initial.size)
    setAlign(initial.align)
    setBold(initial.bold)
  }

  function controlsPanel() {
    return h("div", { class: "panel" }, [
      h("div", { class: "field" }, [
        h("div", { class: "label" }, "图案"),
        h("div", { class: "segments", role: "group", "aria-label": "图案" }, patterns.map((item) =>
          h("label", { "data-selected": () => String(pattern() === item) }, [
            h("input", {
              id: item[0], type: "radio", name: "pattern", value: item[0], checked: () => pattern() === item,
              change: ({ checked }) => { if (checked) setPattern(item) },
            }),
            h("span", null, item[1]),
          ]))),
      ]),
      h("div", { class: "field" }, [
        h("div", { class: "row" }, [
          h("span", { class: "label" }, "条数"),
          h("div", { class: "stepper" }, [
            h("button", {
              id: "less", type: "button", "aria-label": "减少条数",
              disabled: () => count() === minCount ? "" : null,
              click: () => { setCount((value) => Math.max(minCount, value - countStep)) },
            }, "−"),
            h("span", { id: "count" }, count),
            h("button", {
              id: "more", type: "button", "aria-label": "增加条数",
              disabled: () => count() === maxCount ? "" : null,
              click: () => { setCount((value) => Math.min(maxCount, value + countStep)) },
            }, "+"),
          ]),
        ]),
        h("div", {
          id: "progress", role: "progressbar", "aria-label": "条数",
          "aria-valuenow": () => String(count()), "aria-valuemin": "0", "aria-valuemax": String(maxCount),
        }, h("div", { class: "fill", style: () => `width:${100 * count() / maxCount}%` })),
      ]),
      h("label", { class: "toggle" }, [
        h("span", null, "圆角端点"),
        h("input", {
          id: "round", type: "checkbox", checked: round, "aria-checked": () => String(round()),
          change: ({ checked }) => { setRound(checked) },
        }),
      ]),
      h("button", {
        id: "options", type: "button", class: "row", "aria-controls": "advanced",
        "aria-expanded": () => String(expanded()), click: () => { setExpanded((value) => !value) },
      }, [h("span", null, "更多选项"), h("span", { class: "action" }, () => expanded() ? "收起" : "展开")]),
      () => expanded() && h("div", { id: "advanced" },
        toggle("invert", "反转配色", inverted, () => setInverted((value) => !value))),
    ])
  }

  function colorsPanel() {
    const [scrolled, setScrolled] = createSignal(false)
    const [searchFocus, setSearchFocus] = createSignal(0)
    const visible = createMemo(() => matching(query(), reversed()))
    const resultCount = createMemo(() => visible().length)
    const search = (value: string) => {
      if (value === query()) return
      setScrolled(false)
      setQuery(value)
    }

    function swatch(sample: Ink) {
      const selected = () => ink() === sample
      return h("button", {
        id: `ink-${sample.hex.slice(1)}`, type: "button", class: "swatch",
        "aria-pressed": () => String(selected()), click: () => { setInk(sample) },
      }, [
        h("span", { class: "chip", style: `background:${sample.hex}` }),
        h("span", { class: "name" }, sample.name),
        h("span", { class: "hex" }, sample.hex),
        () => selected() && h("span", { class: "picked" }, "已选"),
      ])
    }

    // Each immutable sample corresponds to one key, including through filtering.
    const rows = mapArray(visible, swatch, {
      fallback: () => h("p", { id: "empty" }, "没有匹配的颜色，请更换关键词。"),
    })
    return h("div", { class: "panel" }, [
      h("div", { class: "field" }, [
        h("label", { class: "label", for: "search" }, "按名称或色值筛选"),
        h("div", { class: "row" }, [
          h("input", {
            id: "search", type: "text", placeholder: "颜色名称或十六进制色值", value: query, input: search,
            "blitz:focus": () => searchFocus() ? String(searchFocus()) : undefined,
            keydown: {
              preventDefault: true,
              handler({ key, isComposing }) {
                if (key !== "Escape" || isComposing || !query()) return { handled: false }
                search("")
              },
            },
          }),
          h("button", {
            id: "clear", type: "button", class: "secondary",
            disabled: () => query() === "" ? "" : null,
            click: () => {
              search("")
              setSearchFocus((token) => token + 1)
            },
          }, "清空"),
        ]),
      ]),
      h("div", { class: "row" }, [
        h("span", { id: "results" }, () => `共 ${resultCount()} 色${scrolled() ? " · 已滚动" : ""}`),
        h("button", {
          id: "reverse", type: "button", class: "action",
          disabled: () => resultCount() < 2 ? "" : null, click: () => { setReversed((value) => !value) },
        }, "反转顺序"),
      ]),
      h("div", {
        id: "palette", "blitz:scroll-reset": query,
        scroll: ({ top }) => { setScrolled(top > 0) },
      }, rows),
    ])
  }

  function typePanel() {
    return h("div", { class: "panel" }, [
      h("div", { class: "field" }, [
        h("label", { class: "label", for: "title" }, "海报标题"),
        h("input", { id: "title", type: "text", placeholder: "输入标题", value: title, input: (value) => { setTitle(value) } }),
      ]),
      h("div", { class: "field" }, [
        h("div", { class: "label" }, "字号"),
        h("div", { class: "segments", role: "group", "aria-label": "字号" }, sizes.map((pixels) =>
          choice(`size-${pixels}`, `${pixels} px`, () => size() === pixels, () => setSize(pixels)))),
      ]),
      h("div", { class: "field" }, [
        h("div", { class: "label" }, "对齐方式"),
        h("div", { class: "segments", role: "group", "aria-label": "对齐方式" }, alignments.map(([id, label]) =>
          choice(id, label, () => align() === id, () => setAlign(id)))),
      ]),
      toggle("bold", "粗体", bold, () => setBold((value) => !value)),
    ])
  }

  const editor = h("section", { class: "editor", "aria-label": "组件示例" }, [
    h("nav", { class: "tabs", "aria-label": "示例分类" }, tabs.map(([id, label]) =>
      choice(id, label, () => tab() === id, () => setTab(id)))),
    () => {
      switch (tab()) {
        case "controls": return controlsPanel()
        case "colors": return colorsPanel()
        case "type": return typePanel()
      }
    },
  ])

  return h("main", { id: "gallery", "data-theme": () => dark() ? "dark" : "light" }, [
    h("header", { class: "top" }, [
      h("div", { class: "brand" }, [h("h1", null, "Ibex Gallery"), h("span", { class: "engine" }, "Solid")]),
      h("div", { class: "tools" }, [
        toggle("theme", "深色模式", dark, () => setDark((value) => !value)),
        h("button", { id: "reset", type: "button", class: "secondary", click: reset }, "全部重置"),
      ]),
    ]),
    h("div", { class: "workspace" }, [
      h("section", {
        id: "poster", "aria-label": "海报预览", style: () => `--ink:${ink().hex}`,
        "data-inverted": () => String(inverted()),
      }, [
        h("div", { id: "caption", "data-align": align, style: () => `font-size:${size()}px;font-weight:${bold() ? 700 : 400}` }, title),
        h("div", {
          id: "bars", "data-pattern": () => pattern()[0], "data-round": () => String(round()), "aria-hidden": "true",
        }, repeat(count, () => h("span", { class: "bar" }))),
        h("div", { class: "legend" }, [
          h("span", { id: "spec" }, () => `${pattern()[1]} / ${count()}`),
          h("span", { id: "ink" }, () => `${ink().name}  ${ink().hex}`),
        ]),
      ]),
      editor,
    ]),
  ])
}

start(Gallery)
