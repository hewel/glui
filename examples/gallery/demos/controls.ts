import { createPreference } from "@ui-sdk/core"
import { avatar } from "@ui-sdk/core/avatar"
import { carousel } from "@ui-sdk/core/carousel"
import { pagination } from "@ui-sdk/core/pagination"
import { attrs } from "@ui-sdk/core/renderer"
import { timeline } from "@ui-sdk/core/timeline"
import { toolbar } from "@ui-sdk/core/toolbar"
import { alignments, inks, patterns } from "../samples.ts"
import { barClass, common, controlsStyles as sx, parts, shell } from "../appearance.ts"
import { button, h, hint, input, row, stack, status, type Demo } from "./view.ts"

function disclosure(title: string, description: string, key: string, open: boolean, toggle: () => void, first = true, last = true) {
  return h("div", { sx: [sx.disclosure, first && sx.first, last && sx.last] },
    h("button", { sx: sx.trigger, id: `demo-${key}`, "ui:slot": "trigger", "ui:value": key, click: toggle },
      h("span", {}, title), h("span", { sx: shell.readout, "aria-hidden": "true" }, open ? "收起" : "展开")),
    open && h("p", { sx: sx.panel, id: `demo-panel-${key}`, "ui:slot": "panel", "ui:value": key }, description))
}

function gauge(kind: "progress" | "meter", label: string, amount: number) {
  return h("div", { id: "demo-gauge", "ui:root": kind, "ui:value": String(amount), "ui:max": "100" },
    h("div", { sx: parts.row }, h("span", { "ui:slot": "label" }, label),
      h("span", { sx: shell.readout, "ui:slot": "value" }, `${amount}%`)),
    h("div", { sx: sx.gauge, "ui:slot": "track" }, h("div", { sx: parts.fill, "ui:slot": "indicator" })))
}

function pressed(value: boolean) { return { "aria-pressed": String(value) } }

export const controls = {
  accordion: () => {
    const groups = [
      ["focus", "专注模式", "仅允许收藏联系人和重要提醒。其他通知会收进通知中心，结束专注后可一起查看。"],
      ["quiet", "免打扰时段", "每天 22:00 至次日 07:00，通知不弹出，也不播放提示音。"],
      ["screen", "锁屏通知", "锁屏时只显示应用名称，解锁后可查看消息正文。"],
    ]
    let expanded = "focus"
    return () => h("div", { sx: sx.disclosures, "ui:root": "accordion", "ui:value": expanded },
      ...groups.map(([key, title, description], i) => disclosure(title, description, key, expanded === key,
        () => { expanded = expanded === key ? "" : key }, i === 0, i === groups.length - 1)))
  },
  avatar: (ctx) => {
    const profile = avatar({ id: "member" })
    ctx.onDispose(() => profile.destroy())
    let name = "林晓"
    let large = false
    return () => {
      const parts = name.trim().split(/\s+/)
      const short = parts.length > 1 ? parts.slice(0, 2).map(word => Array.from(word)[0]).join("") : Array.from(parts[0]).slice(0, 2).join("")
      return stack(row(h("div", { ...attrs(profile.part("root")), sx: sx.avatar, "data-large": String(large) },
        h("span", { ...attrs(profile.part("fallback")), id: "demo-avatar" }, short.toUpperCase() || "访客")),
        h("span", {}, name.trim() || "访客")),
        input("demo-name", "成员姓名", name, (text) => { name = text }),
        row(button("demo-size", large ? "使用标准头像" : "放大头像", () => { large = !large }, pressed(large)),
          button("demo-clear", "清空姓名", () => { name = "" }, { disabled: !name })),
        hint("未设置照片时，头像使用姓名的前两个字或英文首字母。"))
    }
  },
  button: () => {
    let copies = 0
    return () => stack(row(
      button("demo-copy", "创建副本", () => { copies++ }, { sx: common.filled, "ui:root": "button", "ui:disabled": String(copies >= 3) }),
      button("demo-undo", "撤销", () => { copies-- }, { "ui:root": "button", "ui:disabled": String(copies === 0) })),
      status(copies ? `已创建 ${copies} 份副本${copies === 3 ? "，已达上限" : ""}` : "可创建最多 3 份副本"),
      ...Array.from({ length: copies }, (_, index) => h("p", {}, `潮汐 · 副本 ${index + 1}`)))
  },
  carousel: (ctx) => {
    const slides = carousel({ id: "demo-slides" })
    ctx.onDispose(() => slides.destroy())
    const show = (index: number) => slides.api.setPage((index + patterns.length) % patterns.length + 1)
    return () => {
      const index = slides.api.getPage() - 1
      const [pattern, title] = patterns[index]
      return h("div", { ...attrs(slides.part("root")), sx: common.stack, "aria-label": "图案轮播", keydown(event) {
        if (event.isComposing || !["ArrowLeft", "ArrowRight"].includes(event.key)) return { handled: false }
        show(index + (event.key === "ArrowLeft" ? -1 : 1))
        return { preventDefault: true }
      } },
        h("div", { id: "demo-slide", sx: sx.slide(inks[index * 2].hex), "aria-live": "polite" },
          h("div", { id: "bars", sx: sx.bars, "data-pattern": pattern, "data-round": "true" },
            ...Array.from({ length: 16 }, (_, i) => h("span", { class: barClass(pattern, i) }))), `${title} · ${index + 1} / ${patterns.length}`),
        row(button("demo-back", "上一张", () => show(index - 1)), button("demo-forward", "下一张", () => show(index + 1))))
    }
  },
  collapsible: () => {
    let open = false
    return () => h("div", { "ui:root": "collapsible", "ui:value": String(open) },
      disclosure("电池使用详情", "屏幕 36%　浏览器 22%　音乐 8%　其他 34%", "battery", open, () => { open = !open }))
  },
  meter: () => {
    let index = 0
    const disks = [["系统", 64], ["项目", 87], ["备份", 25]] as const
    return () => stack(gauge("meter", `${disks[index][0]}盘已用空间`, disks[index][1]),
      row(...disks.map(([name], i) => button(`demo-drive-${i}`, name, () => { index = i }, pressed(i === index)))),
      status(`剩余 ${100 - disks[index][1]} GB，共 100 GB`))
  },
  pagination: (ctx) => {
    const pages = pagination({ id: "demo-pages", total: inks.length, pageSize: 3 })
    ctx.onDispose(() => pages.destroy())
    const api = pages.api
    return () => {
      const page = api.getPage()
      return stack(h("div", { id: "demo-inks" }, ...inks.slice((page - 1) * 3, page * 3).map(ink =>
        h("div", { sx: parts.swatch }, h("span", { sx: sx.chip(ink.hex) }), ink.name,
          h("span", { sx: shell.readout }, ink.hex)))),
        row(button("demo-previous-page", "上一页", () => api.previous(), { disabled: page === 1 }),
          ...Array.from({ length: api.getPageCount() }, (_, i) => button(`demo-page-${i + 1}`, String(i + 1),
            () => api.setPage(i + 1), { "aria-current": page === i + 1 ? "page" : undefined })),
          button("demo-next-page", "下一页", () => api.next(), { disabled: page === api.getPageCount() })))
    }
  },
  preferences: () => {
    const density = createPreference({ attribute: "data-density", values: ["compact", "normal", "roomy"], defaultValue: "normal" })
    return () => stack(row(...density.values.map((value, i) => button(`demo-${value}`, ["紧凑", "标准", "宽松"][i],
      () => density.set(value), pressed(density.get().value === value)))),
      h("div", { id: "demo-files", [density.attribute]: density.get().value },
        ...["桌面与壁纸", "通知与专注", "电池与电源"].map(item => h("div", {
          sx: [sx.file, density.get().value === "compact" && sx.compact, density.get().value === "roomy" && sx.roomy],
        }, item))))
  },
  progress: () => {
    let done = 1
    return () => stack(gauge("progress", "导出海报", done * 20),
      row(button("demo-export", "导出下一张", () => { done++ }, { disabled: done === 5, sx: common.filled }),
        button("demo-restart", "重新开始", () => { done = 0 }, { disabled: !done })),
      status(done === 5 ? "5 张海报已全部导出" : `已导出 ${done} / 5 张`))
  },
  "segmented-control": () => {
    let align = 0
    return () => stack(h("div", { sx: parts.segments, "aria-label": "文字对齐", "ui:root": "segmented-control", "ui:value": alignments[align][0] },
      ...alignments.map(([key, label], i) => button(`demo-${key}`, label, () => { align = i }, { sx: sx.segment, "ui:slot": "item", "ui:value": key }))),
      h("div", { sx: sx.alignment, id: "demo-alignment", "data-align": alignments[align][0] }, "潮汐 Tides"))
  },
  separator: () => {
    let vertical = false
    return () => stack(h("div", { sx: sx.separated, "data-vertical": String(vertical) },
      h("span", {}, "系统提示音"), h("div", { sx: sx.separator, id: "demo-separator", "ui:root": "separator", "ui:value": vertical ? "vertical" : "horizontal" }),
      h("span", {}, "媒体音量")),
      row(button("demo-orientation", vertical ? "切换为水平分隔" : "切换为垂直分隔", () => { vertical = !vertical })))
  },
  switch: () => {
    let enabled = false
    return () => stack(h("button", { sx: sx.toggle, id: "demo-switch", "ui:root": "switch", "ui:value": String(enabled),
      click: () => { enabled = !enabled } }, h("span", {}, "免打扰"),
      h("span", { sx: enabled ? parts.trackOn : parts.track, "aria-hidden": "true" },
        h("span", { sx: enabled ? parts.knobOn : parts.knob, "ui:slot": "thumb" }))),
      status(enabled ? "通知将静音并保存在通知中心" : "新通知会弹出并播放提示音"))
  },
  tabs: () => {
    const panels = [["声音", "输出设备：内置扬声器"], ["网络", "连接方式：有线网络"], ["电源", "电源策略：平衡"]]
    let index = 0
    return () => h("div", { "ui:root": "tabs", "ui:value": String(index), sx: common.stack },
      h("div", { sx: sx.tabs, "ui:slot": "list", "aria-label": "系统设置" }, ...panels.map(([name], i) =>
        button(`demo-tab-${i}`, name, () => { index = i }, { sx: parts.tab, "ui:slot": "tab", "ui:value": String(i) }))),
      h("p", { id: "demo-tab-panel", "ui:slot": "panel", "ui:value": String(index) }, panels[index][1]))
  },
  timeline: (ctx) => {
    const events = [["09:12", "新建", "创建空白海报，画布大小 1080 × 1440。"], ["09:24", "排版", "标题居中，字号调整为 48 px。"], ["09:36", "定稿", "使用深海蓝作为底色，保留 20 条波形。"]]
    const history = timeline({ id: "demo-history" })
    ctx.onDispose(() => history.destroy())
    let current = 0
    return () => stack(h("div", { ...attrs(history.part("root")), "aria-label": "版本历史" },
      ...events.map(([time, title], i) => h("div", { sx: sx.timelineRow, ...attrs(history.part("item", {
        value: time, status: i === current ? "current" : i < current ? "complete" : "upcoming",
      })) }, h("span", { sx: [sx.dot, i <= current && sx.done], "aria-hidden": "true" }),
      button(`demo-event-${i}`, `${time}　${title}`, () => { current = i }, { sx: sx.event, ...pressed(i === current) })))),
      status(events[current][2]))
  },
  toggle: () => {
    let pinned = false
    return () => stack(row(button("demo-pin", pinned ? "取消置顶" : "置顶通知", () => { pinned = !pinned }, {
      "ui:root": "toggle", "ui:value": String(pinned),
    })), status(pinned ? "日程提醒已置顶" : "通知按时间排序"),
    ...(pinned ? ["10:15　日程提醒", "10:40　新邮件"] : ["10:40　新邮件", "10:15　日程提醒"]).map(text => h("p", {}, text)))
  },
  toolbar: (ctx) => {
    const tools = toolbar({ id: "demo-tools" })
    ctx.onDispose(() => tools.destroy())
    const active = [false, false, false]
    let cursor = 0
    return () => stack(h("div", { ...attrs(tools.part("root")), sx: common.row, "aria-label": "文字格式" },
      ...["粗体", "斜体", "下划线"].map((label, i) => button(`demo-tool-${i}`, label, () => { active[i] = !active[i]; cursor = i }, {
        ...pressed(active[i]), tabindex: cursor === i ? 0 : -1,
        keydown({ key, isComposing }) {
          if (isComposing || !["ArrowLeft", "ArrowRight", "Home", "End"].includes(key)) return { handled: false }
          cursor = key === "Home" ? 0 : key === "End" ? 2 : (i + (key === "ArrowRight" ? 1 : 2)) % 3
          ctx.focus(`demo-tool-${cursor}`)
          return { preventDefault: true }
        },
      }))), h("p", { sx: sx.sample }, h(active[1] ? "i" : "span", {
        id: "demo-format", sx: [active[0] ? sx.bold : sx.normal, active[2] && sx.underline],
      }, "潮汐 Tides")),
      hint("用左右方向键移动焦点，按空格切换格式。"))
  },
} satisfies Record<string, Demo>
