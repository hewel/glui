import { createMemo, createSignal, mapArray, repeat } from "solid-js"
import { h, start } from "../../adapters/solid.ts"
import { galleryUI } from "./showcase.ts"
import { barClass, chipAttrs, editor as skin, posterAttrs } from "./appearance.ts"
import { alignments, inks, matching, patterns, sizes, tabs, type Ink } from "./samples.ts"

const initial = {
  tab: "controls" as const,
  dark: true,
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

function switchButton(id: string, label: string, checked: () => boolean, onCheckedChange: (next: boolean) => void) {
  return h("button", {
    id, class: id === "bold" ? skin.option : skin.toggle, "ui:root": "switch", "ui:value": () => String(checked()),
    click: () => { onCheckedChange(!checked()) },
  }, [
    h("span", null, label),
    h("span", { class: () => checked() ? skin.trackOn : skin.track, "aria-hidden": "true" },
      h("span", { class: () => checked() ? skin.knobOn : skin.knob, "ui:slot": "thumb" })),
  ])
}

function segments<T>(label: string, options: readonly (readonly [string, string, T])[],
  value: () => T, change: (next: T) => void) {
  return h("div", {
    class: skin.segments, "aria-label": label, "ui:root": "segmented-control", "ui:value": () => String(value()),
  }, options.map(([id, text, item]) =>
    h("button", { id, class: skin.item, "ui:slot": "item", "ui:value": String(item), click: () => { change(item) } }, text)))
}

const sizeOptions = sizes.map((px) => [`size-${px}`, `${px} px`, px] as const)
const alignOptions = alignments.map(([id, text]) => [id, text, id] as const)

function Catalog(close: () => void) {
  return h("section", {
    id: "catalog", class: skin.catalog, "gallery:examples": "",
    keydown: {
      preventDefault: true,
      handler({ key, isComposing }) {
        if (key !== "Escape" || isComposing) return { handled: false }
        close()
      },
    },
  })
}

function Gallery() {
  const [showCatalog, setShowCatalog] = createSignal(true)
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
    setShowCatalog(false)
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
    return [
      h("div", { class: skin.field }, [
        h("div", { class: skin.label }, "图案"),
        h("div", { class: skin.segments, role: "group", "aria-label": "图案" }, patterns.map((item) =>
          h("label", { class: skin.pattern, "data-selected": () => String(pattern() === item) }, [
            h("input", {
              id: item[0], class: skin.radio, type: "radio", name: "pattern", value: item[0], checked: () => pattern() === item,
              change: ({ checked }) => { if (checked) setPattern(item) },
            }),
            h("span", null, item[1]),
          ]))),
      ]),
      h("div", { class: skin.field }, [
        h("div", { class: skin.row }, [
          h("span", { class: skin.countLabel }, "条数"),
          h("div", { class: skin.stepper }, [
            h("button", {
              id: "less", class: skin.step, type: "button", "aria-label": "减少条数",
              disabled: () => count() === minCount ? "" : null,
              click: () => { setCount((value) => Math.max(minCount, value - countStep)) },
            }, "−"),
            h("span", { id: "count", class: skin.count }, count),
            h("button", {
              id: "more", class: skin.step, type: "button", "aria-label": "增加条数",
              disabled: () => count() === maxCount ? "" : null,
              click: () => { setCount((value) => Math.min(maxCount, value + countStep)) },
            }, "+"),
          ]),
        ]),
        h("div", {
          id: "progress", class: skin.progress, "aria-label": "条数", "ui:root": "progress",
          "ui:value": () => String(count()), "ui:max": String(maxCount),
        }, h("div", { class: skin.fill, "ui:slot": "indicator" })),
      ]),
      h("label", { class: skin.round }, [
        h("span", null, "圆角端点"),
        h("input", {
          id: "round", class: skin.checkbox, type: "checkbox", checked: round, "aria-checked": () => String(round()),
          change: ({ checked }) => { setRound(checked) },
        }),
      ]),
      h("div", { "ui:root": "collapsible", "ui:value": () => String(expanded()) }, [
        h("button", {
          id: "options", class: skin.option, "ui:slot": "trigger", click: () => { setExpanded((value) => !value) },
        }, [h("span", null, "更多选项"), h("span", { class: skin.action }, () => expanded() ? "收起" : "展开")]),
        () => expanded() && h("div", { id: "advanced", class: skin.advanced, "ui:slot": "panel" },
          switchButton("invert", "反转配色", inverted, setInverted)),
      ]),
    ]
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
        id: `ink-${sample.hex.slice(1)}`, type: "button", class: skin.swatch,
        "aria-pressed": () => String(selected()), click: () => { setInk(sample) },
      }, [
        h("span", chipAttrs(sample.hex)),
        h("span", { class: skin.name }, sample.name),
        h("span", { class: skin.hex }, sample.hex),
        () => selected() && h("span", { class: skin.picked }, "已选"),
      ])
    }

    // Each immutable sample corresponds to one key, including through filtering.
    const rows = mapArray(visible, swatch, {
      fallback: () => h("p", { id: "empty", class: skin.empty }, "没有匹配的颜色，请更换关键词。"),
    })
    return [
      h("div", { class: skin.field }, [
        h("label", { class: skin.label, for: "search" }, "按名称或色值筛选"),
        h("div", { class: skin.row }, [
          h("input", {
            id: "search", class: skin.search, type: "text", placeholder: "颜色名称或十六进制色值", value: query, input: search,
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
            id: "clear", type: "button", class: skin.clear,
            disabled: () => query() === "" ? "" : null,
            click: () => {
              search("")
              setSearchFocus((token) => token + 1)
            },
          }, "清空"),
        ]),
      ]),
      h("div", { class: skin.row }, [
        h("span", { id: "results", class: skin.muted }, () => `共 ${resultCount()} 色${scrolled() ? " · 已滚动" : ""}`),
        h("button", {
          id: "reverse", class: skin.reverse, "ui:root": "toggle", "ui:value": () => String(reversed()),
          "ui:disabled": () => String(resultCount() < 2), click: () => { setReversed((value) => !value) },
        }, "反转顺序"),
      ]),
      h("div", {
        id: "palette", class: skin.palette, "blitz:scroll-reset": query,
        scroll: ({ top }) => { setScrolled(top > 0) },
      }, rows),
    ]
  }

  function typePanel() {
    return [
      h("div", { class: skin.field }, [
        h("label", { class: skin.label, for: "title" }, "海报标题"),
        h("input", { id: "title", class: skin.input, type: "text", placeholder: "输入标题", value: title, input: (value) => { setTitle(value) } }),
      ]),
      h("div", { class: skin.field }, [
        h("div", { class: skin.label }, "字号"),
        segments("字号", sizeOptions, size, setSize),
      ]),
      h("div", { class: skin.field }, [
        h("div", { class: skin.label }, "对齐方式"),
        segments("对齐方式", alignOptions, align, setAlign),
      ]),
      switchButton("bold", "粗体", bold, setBold),
    ]
  }

  const panels = { controls: controlsPanel, colors: colorsPanel, type: typePanel }
  function workspace() {
    const editor = h("section", {
      class: skin.editor, "aria-label": "组件示例", "ui:root": "tabs", "ui:value": tab,
    }, [
      h("nav", { class: skin.tabs, "aria-label": "示例分类", "ui:slot": "list" }, tabs.map(([id, label]) =>
        h("button", { id, class: skin.tab, "ui:slot": "tab", "ui:value": id, click: () => { setTab(id) } }, label))),
      () => {
        const value = tab()
        return h("div", { id: `panel-${value}`, class: skin.panel, "ui:slot": "panel", "ui:value": value }, panels[value]())
      },
    ])
    const poster = createMemo(() => posterAttrs(ink().hex))
    return h("div", { class: skin.workspace }, [
      h("section", {
        id: "poster", "aria-label": "海报预览", class: () => poster().class, style: () => poster().style,
        "data-inverted": () => String(inverted()),
      }, [
        h("div", { id: "caption", class: skin.caption, "data-align": align, "data-size": () => String(size()), "data-bold": () => String(bold()) }, title),
        h("div", {
          id: "bars", class: skin.bars, "data-pattern": () => pattern()[0], "data-round": () => String(round()), "aria-hidden": "true",
        }, repeat(count, i => h("span", { class: () => barClass(pattern()[0], i) }))),
        h("div", { class: skin.legend }, [
          h("span", { id: "spec" }, () => `${pattern()[1]} / ${count()}`),
          h("span", { id: "ink" }, () => `${ink().name}  ${ink().hex}`),
        ]),
      ]),
      editor,
    ])
  }

  return h("main", { id: "gallery", class: skin.root, "data-theme": () => dark() ? "dark" : "light" }, [
    h("header", { class: skin.top }, [
      h("div", { class: skin.brand }, [h("h1", { class: skin.heading }, "Ibex Gallery"), h("span", { class: skin.engine }, "Solid · UI SDK")]),
      h("div", { class: skin.tools }, [
        h("button", {
          id: "catalog-toggle", class: skin.changePage, "ui:root": "button", "aria-expanded": () => String(showCatalog()),
          click: () => { setShowCatalog((value) => !value) },
        }, () => showCatalog() ? "海报编辑器" : "组件示例"),
        switchButton("theme", "深色模式", dark, setDark),
        h("button", { id: "reset", "ui:root": "button", class: skin.reset, click: reset }, "全部重置"),
      ]),
    ]),
    () => showCatalog() ? Catalog(() => { setShowCatalog(false) }) : workspace(),
  ])
}

start(Gallery, galleryUI)
