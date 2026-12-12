import type { EventMap, Handle, HostExtension } from "../../host/index.ts"
import { ui } from "../../adapters/ui-sdk.ts"
import { catalog, matchingComponents } from "./catalog.ts"
import { common, shell } from "./appearance.ts"
import { collections } from "./demos/collections.ts"
import { dates } from "./demos/dates.ts"
import { fields } from "./demos/fields.ts"
import { overlays } from "./demos/overlays.ts"
import { spatial } from "./demos/spatial.ts"
import { controls } from "./demos/controls.ts"
import { renderer } from "./demos/render.ts"
import { button, h, input, type Context, type Demo, type View } from "./demos/view.ts"

const demos: Record<string, Demo> = { ...controls, ...collections, ...dates, ...fields, ...overlays, ...spatial }
type Entry = typeof catalog[number]

function showcase(root: Handle, host: Parameters<HostExtension>[0], attr: ReturnType<HostExtension>["attr"]) {
  const panel = renderer(host, attr)
  let query = ""
  let rows = catalog
  let selected: Entry | undefined
  let rail: View | undefined
  let render: (() => View) | undefined
  let revision = 0
  let focus: string | undefined
  let reveal: string | undefined
  let scroll: { id: string; top: number } | undefined
  const cleanups: (() => void)[] = []
  const context: Context = {
    focus(id) { focus = id },
    scroll(id, top) { scroll = { id, top } },
    onDispose(callback) { cleanups.push(callback) },
  }

  function dispose() {
    for (const cleanup of cleanups) cleanup()
    cleanups.length = 0
  }

  function open(entry: Entry | undefined) {
    dispose()
    selected = entry
    render = entry && demos[entry.slug](context)
    revision++
    rail = undefined
  }
  open(rows[0])

  function search(value: string) {
    query = value
    rows = matchingComponents(value)
    if (selected !== rows[0]) open(rows[0])
    rail = undefined
  }

  function navigate(index: number, moveFocus: boolean) {
    const next = rows[index]
    if (!next) return
    if (next !== selected) open(next)
    reveal = `component-${next.slug}`
    if (moveFocus) focus = reveal
  }

  function move({ key, isComposing }: EventMap["keydown"], index: number) {
    if (isComposing || !rows.length) return { handled: false }
    switch (key) {
      case "ArrowDown": navigate((index + 1) % rows.length, true); break
      case "ArrowUp": navigate(index <= 0 ? rows.length - 1 : index - 1, true); break
      case "Home": if (index < 0) return { handled: false }; navigate(0, true); break
      case "End": if (index < 0) return { handled: false }; navigate(rows.length - 1, true); break
      case "Enter": if (index >= 0) return { handled: false }; navigate(0, true); break
      default: return { handled: false }
    }
    return { preventDefault: true }
  }

  function navigation() {
    return h("nav", { sx: shell.rail, "aria-label": "组件示例" },
      h("div", { sx: shell.railHeading }, h("h2", { sx: shell.title }, "组件示例"),
        h("span", { id: "catalog-count", sx: shell.readout }, `${rows.length} 项`)),
      input("catalog-search", "搜索名称或用途", query, search, {
        sx: shell.search, "blitz:focus": "search", keydown: (event) => move(event, -1),
      }),
      h("div", { id: "catalog-list", sx: shell.list, "blitz:scroll-reset": query },
        ...rows.map((entry, index) => h("button", {
          id: `component-${entry.slug}`, type: "button", sx: shell.link,
          "aria-current": entry === selected ? "true" : undefined, tabindex: entry === selected ? 0 : -1,
          click: () => navigate(index, false), keydown: (event) => move(event, index),
        }, h("span", {}, entry.name), h("span", { sx: shell.description }, entry.summary.split("，")[0])))))
  }

  function preview() {
    if (!selected || !render) {
      return h("section", { id: "catalog-empty", sx: shell.empty }, h("h2", {}, "没有匹配的组件"),
        button("catalog-clear", "清空搜索", () => { search(""); context.focus("catalog-search") }))
    }
    const index = rows.indexOf(selected)
    return h("section", { id: "example", sx: shell.preview, "aria-labelledby": "demo-title", "blitz:scroll-reset": String(revision) },
      h("div", { sx: shell.heading },
        h("h2", { id: "demo-title" }, selected.name),
        button("demo-reset", "重置示例", () => open(selected), { sx: common.plain })),
      h("p", { id: "demo-summary", sx: shell.summary }, selected.summary),
      h("div", { id: `example-${selected.slug}`, sx: shell.stage }, render()),
      h("div", { sx: shell.nav },
        button("demo-prev", "上一个", () => navigate(index - 1, false), { disabled: index === 0 }),
        h("span", { id: "demo-position", sx: shell.readout }, `${index + 1} / ${rows.length}`),
        button("demo-next", "下一个", () => navigate(index + 1, false), { disabled: index + 1 === rows.length })))
  }

  function view() {
    return h("div", { sx: shell.layout, keydown(event) {
      if (event.key !== "Escape" || event.isComposing || !query) return { handled: false }
      search("")
      context.focus("catalog-search")
      return { preventDefault: true }
    } }, rail ??= navigation(), preview())
  }

  return {
    root, dispose, notify: panel.notify,
    flush() {
      panel.update(root, view)
      if (scroll) {
        const node = panel.ids.get(scroll.id)
        if (node) host.tree.scrollTo(node, 0, scroll.top)
        scroll = undefined
      }
      if (reveal) {
        const node = panel.ids.get(reveal)
        if (node) host.tree.scrollIntoView(node)
        reveal = undefined
      }
      if (focus) {
        const node = panel.ids.get(focus)
        if (node) host.focus(node)
        focus = undefined
      }
    },
  }
}

// Mount the same native subtree in an empty section supplied by any frontend.
export const galleryUI: HostExtension = (host) => {
  let root: Handle | undefined
  let active: ReturnType<typeof showcase> | undefined
  const sdk = ui({ ...host, notify: (node, ...event) => (active?.notify ?? host.notify)(node, ...event) })
  return {
    attr(node, name, value) {
      if (name === "gallery:examples") root = value == null ? undefined : node
      else sdk.attr(node, name, value)
    },
    notify: sdk.notify,
    flush(disposing) {
      if (root && (disposing || !host.alive(root))) root = undefined
      if (root !== active?.root) {
        active?.dispose()
        active = root && showcase(root, host, sdk.attr)
      }
      active?.flush()
      sdk.flush(disposing)
    },
  }
}
