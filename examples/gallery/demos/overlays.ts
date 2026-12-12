import { alertDialog } from "@ui-sdk/core/alert-dialog"
import { dialog } from "@ui-sdk/core/dialog"
import { drawer } from "@ui-sdk/core/drawer"
import { attrs, toasterInternals } from "@ui-sdk/core/renderer"
import { createToaster } from "@ui-sdk/core/toast"
import { overlaysStyles as sx, common } from "../appearance.ts"
import { button, h, hint, input, row, stack, status, type Child, type Context, type Demo, type Props } from "./view.ts"

type Keydown = NonNullable<Props["keydown"]>
const consume = { preventDefault: true }
const bubble = { handled: false }
const handled = { handled: true }
const stopPointer = () => handled

function escapeKey(close: () => void): Keydown {
  return ({ key, isComposing }) => {
    if (key !== "Escape" || isComposing) return bubble
    close()
    return consume
  }
}

function trapTab(ctx: Context, stops: readonly string[], index: number): Keydown {
  return ({ key, shiftKey }) => {
    if (key !== "Tab") return bubble
    ctx.focus(stops[(index + (shiftKey ? stops.length - 1 : 1)) % stops.length])
    return consume
  }
}

function listKey(key: string, index: number, count: number, horizontal = false) {
  if (key === "Home") return 0
  if (key === "End") return count - 1
  if (key === (horizontal ? "ArrowRight" : "ArrowDown")) return (index + 1) % count
  if (key === (horizontal ? "ArrowLeft" : "ArrowUp")) return (index + count - 1) % count
  return -1
}

function lead(title: string, description: string) {
  return h("div", { sx: sx.lead }, h("h3", { sx: sx.heading }, title), hint(description))
}

function layer(id: string, props: Props, close: () => void, body: Child, edge = false, outside = true) {
  return h("div", { id: `${id}-layer`, sx: edge ? sx.edgeLayer : sx.layer, keydown: escapeKey(close) },
    h("div", { sx: sx.scrim, "aria-hidden": "true", click: outside ? close : undefined }),
    h("div", { ...props, sx: edge ? sx.drawer : sx.modal }, body))
}

function pane(id: string, props: Props, ...children: Child[]) {
  return h("div", { id, sx: sx.pane, ...props }, ...children)
}

function below(child: Child) {
  return child && h("div", { sx: sx.anchor }, child)
}

function popupTrigger(id: string, label: string, expanded: boolean, controls: string, toggle: () => void, props: Props = {}) {
  return button(id, label, toggle, { "aria-expanded": String(expanded), "aria-controls": expanded ? controls : undefined, ...props })
}

function menuChoices(ctx: Context, id: string, label: string, items: readonly string[], selected: number,
  choose: (index: number) => void, horizontal?: (direction: number) => void) {
  return below(h("div", { sx: sx.menu, id, role: "menu", "aria-labelledby": label },
    ...items.map((item, index) => button(`${id}-${index}`, item, () => choose(index), {
      sx: [common.plain, sx.menuButton, selected === index && sx.selected],
      role: "menuitemradio", tabindex: "-1", "aria-checked": String(selected === index),
      keydown: ({ key, isComposing }) => {
        if (isComposing) return bubble
        if (horizontal && (key === "ArrowRight" || key === "ArrowLeft")) {
          horizontal(key === "ArrowRight" ? 1 : -1)
          return consume
        }
        const next = listKey(key, index, items.length)
        if (next < 0) return bubble
        ctx.focus(`${id}-${next}`)
        return consume
      },
    }))))
}

// Blitz reports movement but not pointerleave. The trigger and flyout claim their
// own moves; moves over the surrounding work area clear only the pointer mode.
function hoverPreview(ctx: Context, anchor: string) {
  let hovered = false, focused = false, pressed = false, ignoreMove = false, ignoreFocus = false
  return {
    isOpen: () => hovered || focused || pressed,
    enter: (({ pointerType }) => { if (!ignoreMove && pointerType !== "touch") hovered = true }) satisfies Props["pointermove"],
    leave: () => { hovered = pressed = ignoreMove = false },
    focus: (({ relatedTargetInside }) => { if (!ignoreFocus && !relatedTargetInside) focused = true }) satisfies Props["focusin"],
    blur: (({ relatedTargetInside }) => {
      if (!relatedTargetInside) {
        pressed = focused = ignoreFocus = false
      }
    }) satisfies Props["focusout"],
    press: () => { ignoreMove = ignoreFocus = false; pressed = true },
    dismiss: (restoreFocus = false) => {
      hovered = focused = pressed = false
      ignoreMove = ignoreFocus = true
      if (restoreFocus) ctx.focus(anchor)
    },
  }
}

const folders = ["参考素材", "评审归档"]
const files = [
  { name: "版式草图", type: "草稿", modified: "昨天 11:05", starred: false },
  { name: "封面定稿", type: "设计稿", modified: "今天 09:40", starred: true },
  { name: "设计规范", type: "文档", modified: "昨天 16:20", starred: false },
]
const sorts = ["按名称", "按修改时间", "星标优先"]
// The source order is by pinyin; the fixture doesn't need an Intl collator.
const fileOrders = [[0, 1, 2], [1, 2, 0], [1, 0, 2]]
const barGroups = [
  { label: "布局", items: ["紧凑列表", "图块视图"] },
  { label: "信息", items: ["仅显示名称", "显示分类"] },
]
const sections = [
  { label: "项目资料", pages: [
    { id: "brief", title: "项目简报", body: "为社区阅览室设计一套门牌、楼层导览和借阅提示。" },
    { id: "assets", title: "素材库", body: "已整理 8 款字体、12 张场地照片和 3 套门牌草图。" },
  ] },
  { label: "交付流程", pages: [
    { id: "review", title: "评审安排", body: "周四 14:00 核对公共区域标识，周五确认印刷版。" },
    { id: "handoff", title: "交付清单", body: "交付可印刷 PDF、可编辑源文件和一份现场安装说明。" },
  ] },
]

export const overlays = {
  "alert-dialog": (ctx) => {
    const id = "demo-alert-dialog", trigger = `${id}-trigger`
    const confirm = alertDialog({ id })
    ctx.onDispose(confirm.destroy)
    const stops = [`${id}-cancel`, `${id}-confirm`]
    let deleted = false
    function close() {
      confirm.api.close()
      ctx.focus(deleted ? `${id}-list` : trigger)
    }
    return () => {
      const open = confirm.get().open
      return pane(id, {}, stack(
        lead("设计草稿", "只清理不再使用的版本，保留当前稿。"),
        h("ul", { sx: sx.list, id: `${id}-list`, tabindex: "-1", "aria-label": "草稿文件" },
          h("li", { id: `${id}-current`, sx: sx.fileRow }, "导览封面 · 当前版本"),
          !deleted && h("li", { id: `${id}-draft`, sx: sx.fileRow }, "导览封面 · 旧版草稿")),
        !deleted && row(button(trigger, "删除旧版草稿…", () => { confirm.api.open(); ctx.focus(stops[0]) },
          { ...attrs(confirm.part("trigger")), sx: common.danger, disabled: open })),
        status(deleted ? "旧版草稿已删除，当前版本仍保留。" : "现有 2 个版本。")),
        open && layer(id, { ...attrs(confirm.part("content")), "aria-describedby": `${id}-description` }, close, stack(
          h("h3", { ...attrs(confirm.part("title")), sx: sx.heading }, "永久删除旧版草稿？"),
          h("p", { id: `${id}-description`, sx: sx.copy }, "「导览封面 · 旧版草稿」将从列表移除，无法撤销。当前版本不受影响。"),
          h("div", { sx: sx.actions },
            button(stops[0], "取消", close, { keydown: trapTab(ctx, stops, 0) }),
            button(stops[1], "永久删除", () => { deleted = true; close() }, { sx: common.danger, keydown: trapTab(ctx, stops, 1) }))), false, false))
    }
  },
  dialog: (ctx) => {
    const id = "demo-dialog", trigger = `${id}-trigger`
    const create = dialog({ id })
    ctx.onDispose(create.destroy)
    const stops = [`${id}-name`, `${id}-cancel`, `${id}-create`]
    const names = [...folders]
    let name = "", error = ""
    function close() { create.api.close(); ctx.focus(trigger) }
    function save() {
      const title = name.trim()
      error = !title ? "请输入资料夹名称。" : names.includes(title) ? "已有同名资料夹，请换个名称。" : ""
      if (error) { ctx.focus(stops[0]); return }
      names.push(title)
      close()
    }
    return () => {
      const open = create.get().open
      return pane(id, {}, stack(
        lead("工作区资料夹", "新建资料夹可以把同一阶段的文件归在一起。"),
        h("ul", { sx: sx.list, id: `${id}-folders` },
          ...names.map((title, index) => h("li", { id: `${id}-folder-${index}`, sx: sx.fileRow }, title))),
        row(button(trigger, "新建资料夹…", () => { name = error = ""; create.api.open(); ctx.focus(stops[0]) },
          { ...attrs(create.part("trigger")), sx: common.filled, disabled: open })), status(`共有 ${names.length} 个资料夹。`)),
        open && layer(id, attrs(create.part("content")), close, stack(
          h("h3", { ...attrs(create.part("title")), sx: sx.heading }, "新建资料夹"),
          h("div", { sx: sx.lead },
            h("label", { for: stops[0], sx: sx.label }, "资料夹名称"),
            input(stops[0], "资料夹名称", name, (text) => { name = text; error = "" }, {
              placeholder: "例如：印刷交付", maxlength: "24", "aria-invalid": String(!!error),
              "aria-describedby": error ? `${id}-error` : undefined,
              keydown: (event) => {
                if (event.key === "Enter" && !event.isComposing) { save(); return consume }
                return trapTab(ctx, stops, 0)(event)
              },
            }),
            !!error && h("p", { id: `${id}-error`, sx: sx.error, role: "alert" }, error)),
          h("div", { sx: sx.actions },
            button(stops[1], "取消", close, { keydown: trapTab(ctx, stops, 1) }),
            button(stops[2], "创建", save, { sx: common.filled, keydown: trapTab(ctx, stops, 2) })))))
    }
  },
  drawer: (ctx) => {
    const id = "demo-drawer", trigger = `${id}-trigger`
    const settings = drawer({ id, side: "right" })
    ctx.onDispose(settings.destroy)
    const stops = [`${id}-type`, `${id}-modified`, `${id}-done`]
    let type = true, modified = true
    function close() { settings.api.close(); ctx.focus(trigger) }
    return () => {
      const open = settings.get().open
      return pane(id, {}, stack(
        lead("交付文件", "在右侧调整列表列项，修改会立即应用。"),
        row(button(trigger, "自定义列…", () => { settings.api.open(); ctx.focus(stops[0]) },
          { ...attrs(settings.part("trigger")), disabled: open })),
        h("div", { role: "table", "aria-label": "交付文件" },
          h("div", { id: `${id}-columns`, role: "row", sx: [sx.fileRow, sx.meta] },
            h("span", { role: "columnheader", sx: sx.tableName }, "文件名"),
            type && h("span", { role: "columnheader", id: `${id}-head-type`, sx: sx.tableCell }, "分类"),
            modified && h("span", { role: "columnheader", id: `${id}-head-date`, sx: sx.tableCell }, "最后修改")),
          ...files.map((file, index) => h("div", { id: `${id}-file-${index}`, role: "row", sx: sx.fileRow },
            h("span", { role: "cell", sx: sx.tableName }, file.name),
            type && h("span", { role: "cell", id: `${id}-file-${index}-type`, sx: sx.tableCell }, file.type),
            modified && h("span", { role: "cell", id: `${id}-file-${index}-date`, sx: sx.tableCell }, file.modified)))),
        status(`当前显示 ${1 + Number(type) + Number(modified)} 列。`)),
        open && layer(id, attrs(settings.part("content")), close, stack(
          h("h3", { ...attrs(settings.part("title")), sx: sx.heading }, "列表列项"),
          hint("文件名始终显示。"),
          button(stops[0], "分类", () => { type = !type }, { sx: type && sx.pressed, "aria-pressed": String(type), keydown: trapTab(ctx, stops, 0) }),
          button(stops[1], "最后修改", () => { modified = !modified }, { sx: modified && sx.pressed, "aria-pressed": String(modified), keydown: trapTab(ctx, stops, 1) }),
          h("div", { sx: sx.actions }, button(stops[2], "完成", close, { sx: common.filled, keydown: trapTab(ctx, stops, 2) }))), true))
    }
  },
  "hover-card": (ctx) => {
    const id = "demo-hover-card", anchor = `${id}-trigger`, card = `${id}-preview`
    const preview = hoverPreview(ctx, anchor)
    let pinned = false
    function close() { preview.dismiss(true) }
    return () => {
      const open = preview.isOpen()
      const flyout = open && h("div", { id: `${id}-flyout`, sx: sx.hoverFlyout, pointermove: preview.enter },
        h("div", { id: card, sx: sx.hoverCard, role: "dialog", "aria-labelledby": `${id}-person` }, stack(
          h("h3", { id: `${id}-person`, sx: sx.heading }, "周宁"),
          h("p", { sx: sx.copy }, "视觉设计 · 负责纸质手册排版、图片授权和印前校对。"),
          row(button(`${id}-pin`, pinned ? "取消常用" : "设为常用联系人", () => { pinned = !pinned },
            { sx: pinned && sx.pressed, "aria-pressed": String(pinned) }),
            button(`${id}-close`, "关闭", close, { sx: common.plain })))))
      return pane(id, { pointermove: preview.leave }, stack(
        lead("导览手册评审", "将鼠标移至负责人姓名，或用 Tab 聚焦，查看她负责的内容。"),
        h("div", { focusin: preview.focus, focusout: preview.blur, keydown: open ? escapeKey(close) : undefined },
          row(h("span", {}, "负责人"), popupTrigger(anchor, "周宁", open, card, preview.press,
            { pointermove: preview.enter, "aria-haspopup": "dialog" })),
          below(flyout)),
        status(pinned ? "常用联系人：周宁" : "尚无常用联系人。")))
    }
  },
  popover: (ctx) => {
    const id = "demo-popover", trigger = `${id}-trigger`, options = `${id}-options`
    const sizes = [{ label: "小号", px: 14 }, { label: "标准", px: 19 }, { label: "大号", px: 25 }]
    let open = false, size = 1
    function close(restore = true) { open = false; if (restore) ctx.focus(trigger) }
    return () => {
      const flyout = open && h("div", { id: options, sx: sx.popover, role: "dialog", "aria-label": "标题字号" }, stack(
        h("h3", { sx: sx.heading }, "标题字号"),
        row(...sizes.map(({ label }, index) => button(`${id}-size-${index}`, label,
          () => { size = index; close() }, { sx: size === index && sx.pressed, "aria-pressed": String(size === index) })))))
      return pane(id, { pointerdown: () => { if (open) close(false) } }, stack(
        lead("入口指示牌", "在预览上方调整标题字号，比较阅读距离。"),
        h("div", { pointerdown: stopPointer,
          focusout: ({ relatedTargetInside }) => { if (open && !relatedTargetInside) close(false) },
          keydown: open ? escapeKey(close) : undefined },
          row(popupTrigger(trigger, "标题字号…", open, options, () => {
            if (open) close()
            else { open = true; ctx.focus(`${id}-size-${size}`) }
          }, { "aria-haspopup": "dialog" })),
          below(flyout)),
        h("div", { sx: sx.sign },
          h("p", { id: `${id}-sign-title`, sx: sx.signTitle(sizes[size].px) }, "请从东门入场"),
          h("p", { sx: sx.meta }, "社区阅览室 · 开馆 09:00–18:00"))))
    }
  },
  toast: (ctx) => {
    const id = "demo-toast", trigger = `${id}-archive`, notification = `${id}-notice`
    const queue = createToaster<string>({ duration: Infinity })
    ctx.onDispose(toasterInternals(queue).attachRegion(true))
    let archived = false
    function archive() {
      archived = true
      queue.success("已归档「展柜尺寸复核」", { id: notification })
      ctx.focus(`${id}-undo`)
    }
    function dismiss(undo: boolean) {
      if (undo) archived = false
      queue.dismiss(notification)
      ctx.focus(undo ? trigger : `${id}-list`)
    }
    return () => {
      const current = queue.toasts()[0]
      return pane(id, {}, stack(
        lead("待处理事项", "归档已处理的事项；通知消失前可以撤销。"),
        h("ul", { sx: sx.list, id: `${id}-list`, tabindex: "-1", "aria-label": "待处理事项" },
          h("li", { id: `${id}-other`, sx: sx.fileRow }, "打印导览手册校样"),
          !archived && h("li", { id: `${id}-task`, sx: sx.fileRow }, "展柜尺寸复核")),
        !archived && row(button(trigger, "归档尺寸复核", archive)),
        archived && !current && row(button(`${id}-restore`, "移回待处理", () => { archived = false; ctx.focus(trigger) })),
        status(archived ? "剩余 1 条待处理事项。" : "共有 2 条待处理事项。")),
        !!current && h("div", { id: notification, sx: sx.toast, keydown: escapeKey(() => dismiss(false)) },
          h("div", { role: "status" }, current.title),
          row(button(`${id}-undo`, "撤销", () => dismiss(true)), button(`${id}-close`, "关闭", () => dismiss(false), { sx: common.plain }))))
    }
  },
  tooltip: (ctx) => {
    const id = "demo-tooltip", anchor = `${id}-trigger`, tip = `${id}-text`
    const preview = hoverPreview(ctx, anchor)
    return () => {
      const open = preview.isOpen()
      return pane(id, { pointermove: preview.leave, pointerdown: () => preview.dismiss() }, stack(
        lead("工作区自动保存", "悬停或聚焦说明按钮，查看草稿保存的位置。"),
        h("div", { pointerdown: stopPointer, focusin: preview.focus, focusout: preview.blur,
          keydown: open ? escapeKey(() => preview.dismiss()) : undefined },
          row(button(anchor, "自动保存说明", preview.press,
            { pointermove: preview.enter, "aria-describedby": open ? tip : undefined })),
          below(open && h("div", { id: `${id}-flyout`, sx: sx.hoverFlyout, pointermove: preview.enter },
            h("div", { id: tip, sx: sx.tooltip, role: "tooltip" }, "草稿保存在此工作区，不会覆盖已发布版本。"))))))
    }
  },
  menu: (ctx) => {
    const id = "demo-menu", trigger = `${id}-trigger`, list = `${id}-choices`
    let open = false, sort = 1
    function close(restore = true) { open = false; if (restore) ctx.focus(trigger) }
    function show(index: number) { open = true; ctx.focus(`${list}-${index}`) }
    return () => pane(id, { pointerdown: () => { if (open) close(false) } }, stack(
      lead("最近编辑", "用操作菜单更改文件列表的排序方式。"),
      h("div", { pointerdown: stopPointer,
        focusout: ({ relatedTargetInside }) => { if (open && !relatedTargetInside) close(false) },
        keydown: open ? escapeKey(close) : undefined },
        row(popupTrigger(trigger, "排序方式…", open, list, () => { if (open) close(); else show(0) }, {
          "aria-haspopup": "menu",
          keydown: ({ key }) => {
            if (key !== "ArrowDown" && key !== "ArrowUp") return bubble
            show(key === "ArrowDown" ? 0 : sorts.length - 1)
            return consume
          },
        })),
        open && menuChoices(ctx, list, trigger, sorts, sort, (index) => { sort = index; close() })),
      h("ol", { id: `${id}-files`, sx: sx.list },
        ...fileOrders[sort].map((index) => {
          const file = files[index]
          return h("li", { id: `${id}-file-${index}`, sx: sx.fileRow },
            h("span", {}, file.name), h("span", { sx: sx.meta }, file.starred ? "已加星标" : file.modified))
        })),
      status(`当前排序：${sorts[sort]}。`)))
  },
  menubar: (ctx) => {
    const id = "demo-menubar"
    const trigger = (index: number) => `${id}-trigger-${index}`
    const list = (index: number) => `${id}-choices-${index}`
    const values = [0, 0]
    let open = -1, stop = 0
    function close(restore = true) {
      if (open < 0) return
      const previous = open
      open = -1
      if (restore) ctx.focus(trigger(previous))
    }
    function show(group: number, index = 0) {
      open = stop = group
      ctx.focus(`${list(group)}-${index}`)
    }
    return () => pane(id, { pointerdown: () => close(false) }, stack(
      lead("文件视图", "用左右方向键切换菜单，用上下方向键选择命令。"),
      h("div", { role: "menubar", "aria-label": "文件视图菜单", sx: sx.bar,
        pointerdown: stopPointer, keydown: open >= 0 ? escapeKey(close) : undefined,
        focusout: ({ relatedTargetInside }) => { if (!relatedTargetInside) close(false) } },
        ...barGroups.map((group, index) => h("div", { id: `${id}-group-${index}`, role: "none" },
          popupTrigger(trigger(index), group.label, open === index, list(index),
            () => { if (open === index) close(); else show(index) }, {
              sx: [common.plain, open === index && sx.selected], role: "menuitem",
              "aria-haspopup": "menu", tabindex: stop === index ? "0" : "-1",
              focus: () => { stop = index },
              keydown: ({ key }) => {
                if (key === "ArrowDown" || key === "ArrowUp") {
                  show(index, key === "ArrowDown" ? 0 : group.items.length - 1)
                  return consume
                }
                const next = listKey(key, index, barGroups.length, true)
                if (next < 0) return bubble
                if (open >= 0) show(next)
                else { stop = next; ctx.focus(trigger(next)) }
                return consume
              },
            }),
          open === index && menuChoices(ctx, list(index), trigger(index), group.items, values[index], (choice) => {
            values[index] = choice
            close()
          }, (direction) => show((index + direction + barGroups.length) % barGroups.length))))),
      h("ul", { id: `${id}-files`, sx: values[0] ? sx.tiles : sx.list },
        ...files.map((file, index) => h("li", { id: `${id}-file-${index}`, sx: values[0] ? sx.tile : sx.fileRow },
          h("span", {}, file.name),
          values[1] === 1 && h("span", { id: `${id}-category-${index}`, sx: sx.meta }, file.type)))),
      status(`${barGroups[0].items[values[0]]} · ${barGroups[1].items[values[1]]}`)))
  },
  "navigation-menu": (ctx) => {
    const id = "demo-navigation-menu"
    const trigger = (index: number) => `${id}-trigger-${index}`
    const link = (pageId: string) => `${id}-${pageId}`
    let open = -1, current = sections[0].pages[0]
    function close(restore = true) {
      if (open < 0) return
      const previous = open
      open = -1
      if (restore) ctx.focus(trigger(previous))
    }
    return () => pane(id, { pointerdown: () => close(false) }, stack(
      h("nav", { "aria-label": "阅览室导览项目", pointerdown: stopPointer,
        focusout: ({ relatedTargetInside }) => { if (!relatedTargetInside) close(false) },
        keydown: open >= 0 ? escapeKey(close) : undefined },
        row(...sections.map(({ label, pages }, index) => popupTrigger(trigger(index), label, open === index, `${id}-links-${index}`,
          () => { if (open === index) close(); else open = index }, {
            keydown: ({ key }) => {
              if (key === "ArrowDown" || key === "ArrowUp") {
                open = index
                ctx.focus(link(pages[key === "ArrowDown" ? 0 : pages.length - 1].id))
                return consume
              }
              const next = listKey(key, index, sections.length, true)
              if (next < 0) return bubble
              if (open >= 0) open = next
              ctx.focus(trigger(next))
              return consume
            },
          }))),
        below(open >= 0 && h("ul", { id: `${id}-links-${open}`, sx: sx.navLinks },
          ...sections[open].pages.map((page, index, pages) => h("li", { id: `${link(page.id)}-row`, sx: sx.navItem },
            button(link(page.id), page.title, () => { current = page; close(false); ctx.focus(`${id}-title`) }, {
              sx: [common.plain, sx.menuButton, current === page && sx.selected],
              "aria-current": current === page ? "page" : undefined,
              keydown: ({ key }) => {
                const next = listKey(key, index, pages.length)
                if (next < 0) return bubble
                ctx.focus(link(pages[next].id))
                return consume
              },
            })))))),
      h("section", { sx: sx.page, "aria-labelledby": `${id}-title` },
        h("h3", { id: `${id}-title`, tabindex: "-1", sx: sx.heading }, current.title),
        h("p", { id: `${id}-page`, sx: sx.copy }, current.body))))
  },
} satisfies Record<string, Demo>
