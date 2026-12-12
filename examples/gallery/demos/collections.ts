import { createListbox, createTreeCollection, definePrimitive, treeDataNodes, type ListFilter, type ListItem, type TreeItemData } from "@ui-sdk/core"
import { listbox, type ListboxOptions } from "@ui-sdk/core/listbox"
import { select, type SelectOptions } from "@ui-sdk/core/select"
import { tokenInput, type Token } from "@ui-sdk/core/token-input"
import type { EventMap } from "../../../host/index.ts"
import { collectionsStyles as sx, common } from "../appearance.ts"
import { button, h, hint, input, row, stack, status, type Child, type Context, type Demo, type Props } from "./view.ts"

type Key = EventMap["keydown"]
type Item = ListItem & { note?: string }
type Choices = { items: Item[]; query?: () => string; filter?: ListFilter }
const handled = { preventDefault: true } as const
const unhandled = { handled: false } as const
const isPlainKey = (key: Key) => !key.isComposing && !key.altKey && !key.ctrlKey && !key.metaKey && !key.shiftKey
const isActivation = (key: string) => key === "Enter" || key === " "

// The SDK's locale matcher needs Intl.Collator. These examples only need literal
// Chinese and ASCII search, so supply matchers while keeping the SDK's list model.
const contains = (item: ListItem, query: string) => {
  const term = query.trim().toLowerCase()
  return item.label.toLowerCase().includes(term) || !!item.keywords?.some((word) => word.toLowerCase().includes(term))
}
const commandScore = (item: ListItem, query: string) => {
  if (contains(item, query)) return 2
  const label = item.label.toLowerCase()
  let at = 0
  for (const char of query.trim().toLowerCase()) {
    at = label.indexOf(char, at) + 1
    if (!at) return 0
  }
  return 1
}

const collection = definePrimitive({
  name: "gallery-collection",
  options: { items: "value", query: "value", filter: "value" },
  state: (_options: Choices) => ({ highlighted: null as string | null }),
  api: (ctx) => createListbox(ctx, {
    key: "highlighted", focus: "virtual", items: () => ctx.options().items,
    query: ctx.options().query, filter: () => ctx.options().filter ?? false,
  }),
  slots: () => ({}),
})

function choices(ctx: Context, name: string, options: Choices) {
  const model = collection({ id: `demo-${name}`, ...options })
  ctx.onDispose(() => model.destroy())
  const api = model.api
  const id = `demo-${name}-list`
  const active = () => api.activeId(model.get())
  const visible = () => api.items() as Item[] // this adapter supplies flat item data
  function move(key: string, edges = false) {
    switch (key) {
      case "ArrowDown": api.move(1); break
      case "ArrowUp": api.move(-1); break
      case "Home": if (!edges) return false; api.move("first"); break
      case "End": if (!edges) return false; api.move("last"); break
      default: return false
    }
    return true
  }
  function field(open: boolean, editable = true): Props {
    return {
      role: "combobox", "aria-haspopup": "listbox", "aria-expanded": String(open),
      "aria-autocomplete": editable ? "list" : undefined,
      "aria-controls": open ? id : undefined, "aria-activedescendant": open ? active() : undefined,
    }
  }
  function panel(label: string, choose: (item: Item) => void, empty: string,
    props: Props = {}, selected?: (item: Item) => boolean) {
    const items = visible()
    const state = model.get()
    const focusable = props.tabindex === "0"
    return h("div", { id: `${id}-panel`, sx: focusable ? sx.focusablePanel : sx.panel },
      h("div", { id, role: "listbox", "aria-label": label, sx: [sx.list, focusable && sx.focusableList], ...props },
        ...items.map((item) => {
          const attrs = api.attrs(state, { key: item.value, props: item })
          const highlighted = state.highlighted === item.value
          const chosen = selected ? selected(item) : highlighted
          return h("button", {
            ...attrs, id: attrs.id, type: "button", role: "option", tabindex: "-1",
            sx: [sx.choice, item.disabled ? sx.disabledChoice : sx.choiceHover, highlighted && sx.highlightedChoice, chosen && sx.selectedChoice],
            disabled: item.disabled, "aria-selected": String(chosen),
            click: item.disabled ? undefined : () => choose(item),
            pointerdown: (event) => event.button === 0 && event.pointerType !== "touch" ? handled : unhandled,
          }, h("span", {}, item.label), item.note && h("span", { sx: chosen ? sx.note : sx.mutedNote }, item.note))
        })),
      !items.length && h("p", { id: `${id}-empty`, sx: sx.empty, role: "status" }, empty))
  }
  return { field, panel, move, active, first: () => api.move("first"), highlight: api.highlight, key: () => model.get().highlighted }
}

function label(id: string, text: string) {
  return h("label", { for: id, sx: sx.label }, text)
}

function popupStack(onLeave: () => void, ...children: Child[]) {
  return h("div", {
    sx: common.stack,
    focusout: ({ relatedTargetInside }) => { if (!relatedTargetInside) onLeave() },
  }, ...children)
}

const titles: Item[] = [
  { value: "access", label: "申请仓库权限", note: "访问控制", keywords: ["access"] },
  { value: "release", label: "安排客户端发布", note: "发布管理", keywords: ["release"] },
  { value: "build", label: "排查构建失败", note: "持续集成", keywords: ["build"] },
]

const people: Item[] = [
  { value: "lin-design", label: "林晓", note: "设计团队", keywords: ["设计", "design", "lin"] },
  { value: "lin-platform", label: "林晓", note: "平台团队", keywords: ["平台", "platform", "lin"] },
  { value: "zhou", label: "周岚", note: "发布团队", keywords: ["发布", "release", "zhou"] },
]
const recipient = (item: Item) => `${item.label}（${item.note}）`

const commands: Item[] = [
  { value: "wrap", label: "切换自动换行", note: "编辑器", keywords: ["wrap"] },
  { value: "numbers", label: "切换行号", note: "编辑器", keywords: ["line numbers"] },
  { value: "reset", label: "恢复默认显示", note: "编辑器", keywords: ["reset"] },
]

const feeds: Item[] = [
  { value: "build", label: "构建完成", note: "流水线结束" },
  { value: "review", label: "评审请求", note: "需要你的意见" },
  { value: "release", label: "版本发布", note: "已部署到生产" },
]
const intervals: Item[] = [
  { value: "daily", label: "每天", note: "每天 09:00" },
  { value: "weekly", label: "每周", note: "周一 09:00" },
  { value: "monthly", label: "每月", note: "每月 1 日 09:00", disabled: true },
  { value: "manual", label: "不自动发送", note: "只保存草稿" },
]

const documents: TreeItemData[] = [
  { value: "src", label: "src", children: [
    { value: "views", label: "views", children: [
      { value: "gallery", label: "gallery.ts" },
    ] },
    { value: "entry", label: "main.ts" },
  ] },
  { value: "docs", label: "docs", children: [
    { value: "handbook", label: "release.md" },
  ] },
  { value: "readme", label: "README.md" },
]
const nodes = treeDataNodes(documents)
const projectTree = createTreeCollection(nodes)
const files = new Map(nodes.map(({ key, item }) => [key, item.label]))

const projects: Item[] = [
  { value: "platform", label: "平台迁移", note: "架构项目", keywords: ["platform"] },
  { value: "release", label: "客户端发布", note: "发布项目", keywords: ["release"] },
  { value: "design", label: "设计系统", note: "设计项目", keywords: ["design"] },
]

const tokenTemplates = [
  { type: "file", value: "build-log", label: "构建报告" },
  { type: "file", value: "deploy-list", label: "部署清单" },
]

export const collections = {
  autocomplete(ctx) {
    const id = "demo-autocomplete-input"
    let text = "", saved = "", open = false
    const list = choices(ctx, "autocomplete", { items: titles, query: () => text, filter: contains })
    function close() { open = false; list.highlight(null) }
    function choose(item: Item) { text = item.label; close(); ctx.focus(id) }
    function save() { if (text.trim()) { saved = text.trim(); close() } }
    return () => popupStack(close,
      label(id, "工单标题"),
      input(id, "工单标题", text, (next) => {
        text = next
        open = !!next.trim()
        list.highlight(null)
      }, {
        ...list.field(open), placeholder: "输入关键词，例如「权限」",
        keydown: (e) => {
          if (!isPlainKey(e)) return unhandled
          if (e.key === "ArrowDown" || e.key === "ArrowUp") { open = true; list.move(e.key); return handled }
          if (e.key === "Escape" && open) { close(); return handled }
          if (e.key === "Enter") {
            if (e.repeat) return handled
            const found = open && titles.find((item) => item.value === list.key())
            if (found) choose(found); else save()
            return handled
          }
          if (e.key === "Tab" && open) close()
          return unhandled
        },
      }),
      open && list.panel("标题建议", choose, "没有匹配的模板，仍可保存自定义标题。"),
      row(button("demo-autocomplete-save", "保存标题", save, { sx: common.filled, disabled: !text.trim() })),
      status(saved ? `已保存标题：${saved}` : "可使用建议模板，也可以保存自定义标题。"),
    )
  },

  combobox(ctx) {
    const id = "demo-combobox-input"
    let query = "", open = false
    const selected = new Set<string>()
    const list = choices(ctx, "combobox", { items: people, query: () => query, filter: contains })
    function close() { open = false; query = ""; list.highlight(null) }
    function toggle(item: Item) {
      if (!selected.delete(item.value)) selected.add(item.value)
      query = ""
      open = true
      list.highlight(item.value)
      ctx.focus(id)
    }
    function remove(item: Item) {
      selected.delete(item.value)
      ctx.focus(id)
    }
    return () => {
      const recipients = people.filter((item) => selected.has(item.value))
      return popupStack(close,
        label(id, "抄送给"),
        recipients.length > 0 && h("div", { id: "demo-combobox-recipients", sx: common.row },
          ...recipients.map((item) => button(`demo-combobox-remove-${item.value}`, `移除 ${recipient(item)}`, () => remove(item)))),
        row(input(id, "搜索团队成员", query, (next) => { query = next; open = true; list.highlight(null) }, {
          ...list.field(open), placeholder: "搜索姓名或团队",
          sx: sx.comboField,
          click: () => { open = true },
          keydown: (e) => {
            if (!isPlainKey(e)) return unhandled
            if (e.key === "ArrowDown" || e.key === "ArrowUp") { open = true; list.move(e.key); return handled }
            if (e.key === "Escape" && open) { close(); return handled }
            if (e.key === "Enter" && open) {
              if (e.repeat) return handled
              const item = people.find((candidate) => candidate.value === list.key())
              if (item) { toggle(item); return handled }
            }
            if (e.key === "Tab" && open) close()
            return unhandled
          },
        }), button("demo-combobox-toggle", open ? "收起名单" : "显示名单", () => {
          if (open) close(); else { open = true; ctx.focus(id) }
        }, { "aria-expanded": String(open), "aria-controls": open ? "demo-combobox-list" : undefined })),
        open && list.panel("团队成员", toggle, "没有匹配的成员。试试输入团队名称。",
          { "aria-multiselectable": "true" }, (item) => selected.has(item.value)),
        status(recipients.length ? `将抄送给 ${recipients.map(recipient).join("、")}` : "尚未选择抄送人，可添加多位成员。"),
      )
    }
  },

  command(ctx) {
    const id = "demo-command-input"
    const source = 'const report = { title: "构建报告", includeDependencies: true };'
    let query = "", wrap = false, numbers = true
    const list = choices(ctx, "command", { items: commands, query: () => query, filter: commandScore })
    list.first()
    function search(next: string) { query = next; list.first() }
    function run(item: Item) {
      if (item.value === "wrap") wrap = !wrap
      else if (item.value === "numbers") numbers = !numbers
      else { wrap = false; numbers = true }
      search("")
      ctx.focus(id)
    }
    return () => stack(
      label(id, "编辑器命令"),
      input(id, "编辑器命令", query, search, {
        ...list.field(true), placeholder: "搜索命令，例如「行号」",
        keydown: (e) => {
          if (!isPlainKey(e)) return unhandled
          if (list.move(e.key)) return handled
          if (e.key === "Escape" && query) { search(""); return handled }
          if (e.key === "Enter") {
            if (e.repeat) return handled
            const item = commands.find((candidate) => candidate.value === list.key())
            if (item) { run(item); return handled }
          }
          return unhandled
        },
      }),
      list.panel("可运行命令", run, "没有匹配的命令。试试搜索「换行」。"),
      h("div", { id: "demo-command-preview", sx: sx.preview },
        wrap
          ? h("code", {}, `${numbers ? "1\u00a0 " : ""}${source}`)
          : h("pre", { sx: sx.previewLine }, h("code", {}, `${numbers ? "1  " : ""}${source}`))),
      status(`预览：${wrap ? "自动换行" : "不换行"}，${numbers ? "显示行号" : "隐藏行号"}。`),
    )
  },

  listbox(ctx) {
    const list = choices(ctx, "listbox", { items: feeds })
    list.highlight("build")
    const options: ListboxOptions<string> & { id: string } = {
      id: "demo-listbox-model", items: feeds, value: "build", virtualFocus: true,
      onValueChange: (value) => { model.setOptions({ ...options, value }) },
    }
    const model = listbox(options)
    ctx.onDispose(() => model.destroy())
    function choose(item: Item) {
      model.api.setValue(item.value)
      list.highlight(item.value)
      ctx.focus("demo-listbox-list")
    }
    return () => {
      const selected = model.api.getValue()
      const feed = feeds.find((item) => item.value === selected)
      return stack(
        hint("选择一种桌面通知。方向键移动，回车或空格确认。"),
        list.panel("桌面通知订阅", choose, "", {
          tabindex: "0", "aria-activedescendant": list.active(),
          keydown: (e) => {
            if (!isPlainKey(e)) return unhandled
            if (list.move(e.key, true)) return handled
            if (isActivation(e.key)) {
              const next = feeds.find((item) => item.value === list.key())
              if (next) { choose(next); return handled }
            }
            return unhandled
          },
        }, (item) => item.value === selected),
        status(feed ? `订阅「${feed.label}」：${feed.note}时发送桌面通知。` : "尚未订阅通知。"),
      )
    }
  },

  select(ctx) {
    const id = "demo-select-trigger"
    let open = false
    let selected: string | null = "daily"
    const list = choices(ctx, "select", { items: intervals })
    const options: SelectOptions<string> & { id: string } = {
      id: "demo-select-model", items: intervals, value: selected, virtualFocus: true,
      onValueChange: (value) => { selected = value; model.setOptions({ ...options, value }) },
    }
    const model = select(options)
    ctx.onDispose(() => model.destroy())
    function close() { open = false; list.highlight(null) }
    function show() { open = true; list.highlight(selected) }
    function choose(item: Item) { model.api.setValue(item.value); close(); ctx.focus(id) }
    return () => {
      const interval = intervals.find((item) => item.value === selected)
      return popupStack(close,
        hint("构建摘要按所选频率发送到团队频道。"),
        row(button(id, `发送频率：${interval?.label ?? "请选择"}`, () => { if (open) close(); else show() }, {
          ...list.field(open, false),
          keydown: (e) => {
            if (!isPlainKey(e)) return unhandled
            if (isActivation(e.key) && e.repeat) return handled
            if (!open && (isActivation(e.key) || e.key === "ArrowDown" || e.key === "ArrowUp")) {
              show(); return handled
            }
            if (!open) return unhandled
            if (list.move(e.key, true)) return handled
            if (e.key === "Escape") { close(); return handled }
            if (isActivation(e.key)) {
              const item = intervals.find((candidate) => candidate.value === list.key())
              if (item) choose(item)
              return handled
            }
            return unhandled
          },
        })),
        open && list.panel("发送频率", choose, "", {}, (item) => item.value === selected),
        status(selected === "manual" ? "不自动发送，摘要只保存为草稿。" : `下次发送：${interval?.note ?? "未安排"}。`),
      )
    }
  },

  tree(ctx) {
    let expanded: string[] = []
    let focused = "src", selected = ""
    const id = (key: string) => `demo-tree-${key}`
    function focus(key: string) { focused = key; ctx.focus(id(key)) }
    function toggle(key: string) {
      expanded = expanded.includes(key) ? expanded.filter((other) => other !== key) : [...expanded, key]
    }
    function choose(key: string) {
      if (projectTree.isBranch(key)) toggle(key); else selected = key
      focus(key)
    }
    return () => {
      const visible = projectTree.visible(expanded)
      const path = selected && [...projectTree.ancestors(selected), selected].map((key) => files.get(key)).join("/")
      return stack(
        hint("向右键展开目录或进入子项，向左键折叠或返回上级。回车打开文件。"),
        h("div", { id: "demo-tree", sx: sx.panel, role: "tree", "aria-label": "项目文件" },
          ...visible.map((key, index) => {
            const branch = projectTree.isBranch(key)
            const open = expanded.includes(key)
            const chosen = key === selected
            const level = projectTree.level(key)
            const { index: position, size } = projectTree.position(key)
            return h("button", {
              id: id(key), type: "button", role: "treeitem",
              sx: [sx.choice, sx.choiceHover, sx.treeIndent(level), chosen && sx.selectedChoice],
              tabindex: focused === key ? "0" : "-1", "aria-selected": String(chosen),
              "aria-expanded": branch ? String(open) : undefined, "aria-level": String(level),
              "aria-posinset": String(position), "aria-setsize": String(size),
              focus: () => { focused = key }, click: () => choose(key),
              keydown: (e) => {
                if (!isPlainKey(e)) return unhandled
                switch (e.key) {
                  case "ArrowDown": focus(visible[index + 1] ?? key); break
                  case "ArrowUp": focus(visible[index - 1] ?? key); break
                  case "Home": focus(visible[0]); break
                  case "End": focus(visible[visible.length - 1]); break
                  case "ArrowRight":
                    if (branch && !open) toggle(key)
                    else if (open) focus(projectTree.children(key)[0])
                    break
                  case "ArrowLeft":
                    if (branch && open) toggle(key)
                    else { const parent = projectTree.parent(key); if (parent) focus(parent) }
                    break
                  default: return unhandled
                }
                return handled
              },
            }, h("span", {}, files.get(key)), branch && h("span", { sx: sx.mutedNote, "aria-hidden": "true" }, open ? "已展开" : "目录"))
          })),
        status(path ? `已打开 ${path}` : "选择文件以查看它在项目中的路径。"),
      )
    }
  },

  "trigger-menu"(ctx) {
    const id = "demo-trigger-menu-input"
    let text = "", match: { start: number; end: number; query: string } | undefined
    let insertedDraft = ""
    const list = choices(ctx, "trigger-menu", { items: projects, query: () => match?.query ?? "", filter: contains })
    function close() { match = undefined; list.highlight(null) }
    function edit(next: string) {
      // Native input reports the value, not the caret. Use the end of the edited
      // range, preserving an unchanged suffix when inserting a reference mid-text.
      let start = 0, oldEnd = text.length, end = next.length
      while (start < oldEnd && start < end && text[start] === next[start]) start++
      while (oldEnd > start && end > start && text[oldEnd - 1] === next[end - 1]) { oldEnd--; end-- }
      text = next
      insertedDraft = ""
      const found = /(?:^|[\s(（])([@＠])([^@＠\s,，。；：！？、/()]*)$/.exec(next.slice(0, end))
      if (!found) { close(); return }
      // Do not offer a partial replacement when the caret is inside a word.
      if (end < next.length && !/[\s,，。；：！？、/()（）]/.test(next[end])) { close(); return }
      match = { start: end - found[1].length - found[2].length, end, query: found[2] }
      list.first()
    }
    function choose(item: Item) {
      if (!match) return
      const suffix = text.slice(match.end)
      text = `${text.slice(0, match.start)}@${item.label}${suffix && /^\s/.test(suffix) ? "" : " "}${suffix}`
      insertedDraft = text.trimEnd()
      close()
      ctx.focus(id)
    }
    return () => popupStack(close,
      label(id, "交接备注"),
      input(id, "交接备注", text, edit, {
        ...list.field(!!match), placeholder: "例如：请关注 @平台",
        click: close,
        keydown: (e) => {
          if (!match || !isPlainKey(e)) return unhandled
          if (list.move(e.key)) return handled
          if (e.key === "Escape") { close(); return handled }
          if (e.key === "Enter" || e.key === "Tab") {
            const item = projects.find((candidate) => candidate.value === list.key())
            if (item) { choose(item); return handled }
          }
          if (["ArrowLeft", "ArrowRight", "Home", "End"].includes(e.key)) close()
          return unhandled
        },
      }),
      match && list.panel("可引用项目", choose, "没有匹配的项目。可以继续输入普通文字。"),
      status(insertedDraft ? `已插入项目引用：${insertedDraft}` : "在句首或空格后输入 @，再输入项目名称。"),
    )
  },

  "token-input"(ctx) {
    const model = tokenInput({ id: "demo-token-model" })
    ctx.onDispose(() => model.destroy())
    const editorId = (key: string) => `demo-token-text-${key}`
    let region = "start", counter = 0
    // Keep the native text runs keyed by the preceding token, not by their
    // offset, so typing or editing earlier text does not replace later editors.
    function runs() {
      const result: { key: string; text: string; start: number; token?: Token }[] = [{ key: "start", text: "", start: 0 }]
      let offset = 0
      for (const part of model.api.getValue()) {
        if (typeof part === "string") { result[result.length - 1].text = part; offset += part.length }
        else result.push({ key: part.id!, text: "", start: ++offset, token: part })
      }
      return result
    }
    function add(template: Token) {
      const parts = runs()
      const current = parts.find((part) => part.key === region) ?? parts[parts.length - 1]
      const at = current.start + current.text.length
      const next = `ref-${++counter}`
      model.api.insert({ ...template, id: next }, { at: { start: at, end: at } })
      region = next
      ctx.focus(editorId(next))
    }
    function remove(id: string) {
      const parts = runs()
      const index = parts.findIndex((part) => part.key === id)
      if (model.api.removeToken(id)) {
        region = parts[index - 1].key
        ctx.focus(editorId(region))
      }
    }
    function restore(redo: boolean) {
      if (redo ? !model.api.redo() : !model.api.undo()) return
      const parts = runs()
      if (!parts.some((part) => part.key === region)) region = parts[parts.length - 1].key
      ctx.focus(editorId(region))
    }
    return () => stack(
      hint("编辑交接说明。引用文件会插入当前文本段末尾，可单独移除。"),
      h("div", { id: "demo-token-editor", sx: sx.tokenEditor, role: "group", "aria-label": "交接说明" },
        ...runs().map(({ key, token, text, start }, index) => h("div", { id: `demo-token-run-${key}`, sx: sx.tokenRun },
          token && button(`demo-token-remove-${key}`, token.label, () => remove(key), {
            sx: sx.token, "aria-label": `移除引用：${token.label}`, title: `移除引用：${token.label}`,
          }),
          input(editorId(key), `说明第 ${index + 1} 段`, text, (next) => {
            model.api.insert(next, { at: { start, end: start + text.length }, reason: "input-change" })
          }, {
            sx: sx.tokenField, placeholder: key === "start" ? "输入说明" : "继续输入", focus: () => { region = key },
            keydown: (e) => {
              if (e.isComposing) return unhandled
              if (!e.altKey && (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z") {
                restore(e.shiftKey); return handled
              }
              if (token && !text && e.key === "Backspace" && isPlainKey(e)) { remove(key); return handled }
              return unhandled
            },
          })))),
      row(...tokenTemplates.map((template) => button(`demo-token-add-${template.value}`, `插入${template.label}`, () => add(template))),
        button("demo-token-undo", "撤销", () => restore(false), { sx: common.plain, disabled: !model.api.canUndo() })),
      status(model.api.getLabel().trim() ? `交接说明：${model.api.getLabel().trim()}` : "交接说明为空。"),
    )
  },
} satisfies Record<string, Demo>
