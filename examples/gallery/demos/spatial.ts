import { contrastRatio, formatColor, parseColor, type Color } from "@ui-sdk/core/color"
import { colorPicker } from "@ui-sdk/core/color-picker"
import { rating } from "@ui-sdk/core/rating"
import { resizable } from "@ui-sdk/core/resizable"
import { slider } from "@ui-sdk/core/slider"
import { visibleWaterfallRows, waterfall, type WaterfallData } from "@ui-sdk/core/waterfall"
import type { Style } from "lusx-ts"
import { spatialStyles as sx, common } from "../appearance.ts"
import { button, h, hint, input, row, stack, status, type Context, type Demo, type Props } from "./view.ts"
import type { EventMap } from "../../../host/index.ts"

const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value))
const handled = { preventDefault: true }
const unhandled = { handled: false }
type Pointer = EventMap["pointerdown"]

function grab(ctx: Context, id: string, start: (event: Pointer) => void | (() => void),
  move: (event: Pointer) => void, finish?: (canceled: boolean) => void) {
  let pointer: number | undefined
  let restore: (() => void) | undefined
  function stop(canceled: boolean) {
    if (pointer === undefined) return
    pointer = undefined
    if (canceled) restore?.()
    restore = undefined
    finish?.(canceled)
  }
  const events = {
    pointerdown(event) {
      if (pointer !== undefined || !event.isPrimary || event.button !== 0) return unhandled
      pointer = event.pointerId
      ctx.focus(id)
      restore = start(event) || undefined
      return { preventDefault: true, capturePointer: true }
    },
    pointermove(event) { if (event.pointerId === pointer) move(event) },
    pointerup(event) { if (event.pointerId === pointer) { move(event); stop(false) } },
    pointercancel(event) { if (event.pointerId === pointer) stop(true) },
    lostpointercapture(event) { if (event.pointerId === pointer) stop(true) },
  } satisfies Props
  return { events, stop, active: () => pointer !== undefined }
}

function rangeKey(event: EventMap["keydown"], value: number, min: number, max: number, step: number) {
  if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return undefined
  const stride = step * (event.shiftKey ? 10 : 1)
  switch (event.key) {
    case "ArrowDown": case "ArrowLeft": return value - stride
    case "ArrowUp": case "ArrowRight": return value + stride
    case "PageDown": return value - 10 * step
    case "PageUp": return value + 10 * step
    case "Home": return min
    case "End": return max
  }
}

// The host reports CSS-pixel offsets but no element bounds. A fixed lane keeps
// track presses and the captured drag in the same coordinate system.
function sliderLane(ctx: Context, id: string, label: string, width: number, max: number,
  get: () => number, set: (next: number) => void, step: number, valueText: (value: number) => string,
  compact = false) {
  function setAt(x: number) { set(clamp(Math.round((x - 2) * max / (width - 4)), 0, max)) }
  let origin = 0
  const pointer = grab(ctx, id, (event) => {
    const before = get()
    origin = event.clientX - event.offsetX
    setAt(event.offsetX)
    return () => set(before)
  }, (event) => setAt(event.clientX - origin))
  const target = sx.slider(width)
  return () => {
    const value = get(), ratio = value / max
    const x = 2 + ratio * (width - 4)
    const dragging = pointer.active(), half = dragging ? 1 : 2
    const leftEnd = x - half - 4, rightStart = x + half + 4
    return h("div", {
      id, sx: target, role: "slider", tabindex: "0", "aria-label": label,
      "aria-valuemin": "0", "aria-valuemax": String(max), "aria-valuenow": String(value), "aria-valuetext": valueText(value),
      "data-dragging": String(dragging), ...pointer.events,
      keydown(event) {
        if (event.key === "Escape" && pointer.active()) { pointer.stop(true); return handled }
        const next = rangeKey(event, get(), 0, max, step)
        if (next === undefined) return unhandled
        set(clamp(next, 0, max))
        return handled
      },
    },
    leftEnd > 0 && h("div", { id: `${id}-fill`, sx: sx.sliderFill(leftEnd, compact), "aria-hidden": "true" }),
    h("div", { id: `${id}-handle`, sx: [sx.sliderHandle(x - half), dragging && sx.sliderDragging], "aria-hidden": "true" }),
    rightStart < width && h("div", { id: `${id}-track`, sx: sx.sliderTrack(rightStart, compact), "aria-hidden": "true" },
      width - rightStart >= 10 && h("div", { sx: sx.sliderStop(compact) })))
  }
}

const inkSwatches = [
  { id: "ocean", name: "海蓝", hex: "#4C7ED9" },
  { id: "clay", name: "赤陶", hex: "#BF634E" },
  { id: "moss", name: "苔绿", hex: "#7D9850" },
  { id: "iris", name: "鸢尾", hex: "#A88EDF" },
].map((swatch) => ({ ...swatch, appearance: sx.inkSwatch(swatch.hex) }))
const black: Color = { space: "srgb", coords: [0, 0, 0], alpha: 1 }
const white: Color = { space: "srgb", coords: [1, 1, 1], alpha: 1 }
const channels = [["red", "红"], ["green", "绿"], ["blue", "蓝"]] as const

const posterWidth = 160, posterHeight = 208, proofSize = 120
const initialCrop = { x: 16, y: 35, zoom: 125 }
const waveform = [10, 17, 26, 19, 37, 53, 34, 47, 62, 49, 36, 26, 21, 13]
function poster(scale: number, left = 0, top = 0) {
  function caption(x: number, y: number, size: number, text: string, kind?: "meta" | "accent") {
    const meta = kind === "meta"
    return h(meta ? "code" : "div", {
      sx: [sx.posterType(x * scale, y * scale, size * scale), meta && sx.posterMeta, kind === "accent" && sx.posterAccent],
    }, text)
  }
  function shape(x: number, y: number, width: number, height: number, tone: Style) {
    return h("div", { sx: [sx.rect(x * scale, y * scale, width * scale, height * scale), tone] })
  }
  return h("div", {
    sx: [sx.rect(left * scale, top * scale, posterWidth * scale, posterHeight * scale), sx.poster], "aria-hidden": "true",
  },
  caption(12, 12, 8, "NIGHT SIGNALS", "meta"),
  caption(126, 12, 8, "VOL. 04", "meta"),
  shape(12, 27, 136, 1, sx.posterRule),
  caption(11, 31, 36, "夜航"),
  caption(77, 66, 36, "现场", "accent"),
  ...waveform.map((height, i) => shape(12 + i * 10, 141 - height / 2, 6, height, i % 3 ? sx.posterWave : sx.posterRule)),
  shape(12, 176, 136, 1, sx.posterRule),
  caption(12, 183, 12, "12.19  20:30", "meta"),
  caption(12, 198, 7, "B1 / 北仓声音实验室", "meta"))
}

const monitorBands = [12, 17, 23, 36, 48, 61, 38, 52, 76, 62, 46, 28, 21, 13]
const splitSpace = 204, splitHandleSize = 24
const splitTop = "demo-split-tracks", splitBottom = "demo-split-notes", splitId = "demo-split-divider"
const logHeight = 204, logRow = 34, scrollId = "demo-log-scroll"
const logs = [
  ["14:12", "读取发布配置"], ["14:13", "锁定依赖版本"], ["14:14", "构建桌面客户端"],
  ["14:15", "整理本地化资源"], ["14:16", "生成更新清单"], ["14:17", "校验安装包签名"],
  ["14:18", "上传调试符号"], ["14:19", "发布到预览通道"], ["14:20", "启动预览实例"],
  ["14:21", "检查启动行为"], ["14:22", "验证新版配置迁移"], ["14:23", "收集预览报告"],
  ["14:24", "同步正式通道"], ["14:25", "刷新下载索引"], ["14:26", "校验分发文件"], ["14:27", "发布完成"],
] as const

const trace: WaterfallData = [
  { value: "startup", label: "主窗口启动", start: 0, duration: 400, children: [
    { value: "config", label: "读取配置", start: 12, duration: 75 },
    { value: "theme", label: "生成主题", start: 61, duration: 114 },
    { value: "fonts", label: "加载字库", start: 96, duration: 180 },
    { value: "frame", label: "合成首帧", start: 281, duration: 119 },
  ] },
  { value: "input", label: "输入就绪", start: 290, duration: 70 },
]
const milestones = [0, 100, 200, 300, 400]
const timeRange: [number, number] = [milestones[0], milestones[milestones.length - 1]]
const logWindow = sx.log(logHeight), logEntry = sx.logRow(logRow)
const cropSource = sx.cropWindow(posterWidth, posterHeight), cropPreview = sx.cropWindow(proofSize, proofSize)
const divider = sx.splitHandle(splitHandleSize)
const scoreText = ["", "很难听清人声", "伴奏盖过人声", "整体清晰，低频偏重", "现场层次清晰", "人声与乐器平衡"]
const stars = [1, 2, 3, 4, 5]

export const spatial = {
  "color-picker": (ctx) => {
    const instance = colorPicker({ id: "demo-ink-model", defaultValue: inkSwatches[0].hex, space: "srgb", format: "hex" })
    ctx.onDispose(instance.destroy)
    const { api } = instance
    let hex = api.getValue().toUpperCase()
    let color = parseColor(hex)!
    let draft = hex, invalid = false
    function choose(next: string) {
      if (api.setValue(next)) {
        hex = api.getValue().toUpperCase()
        color = parseColor(hex)!
      }
      draft = hex
      invalid = false
    }
    const inkSliders = channels.map(([id, label], index) => sliderLane(ctx, `demo-ink-${id}`, `${label}色通道`, 232, 255,
      () => Math.round((color.coords[index] ?? 0) * 255), (value) => {
        const coords: Color["coords"] = [...color.coords]
        coords[index] = value / 255
        choose(formatColor({ space: "srgb", coords, alpha: 1 }, "hex"))
      }, 1, String, true))
    return () => {
      const darkText = contrastRatio(color, black) >= contrastRatio(color, white)
      return stack(
        h("div", { id: "demo-ink-proof", sx: sx.inkProof(hex, darkText) },
          h("strong", { sx: sx.inkTitle }, "夜航现场"), h("code", { sx: sx.inkCode }, hex)),
        row(...inkSwatches.map(({ id, name, hex: swatch, appearance }) => button(`demo-ink-${id}`, "", () => choose(swatch), {
          sx: [appearance, hex === swatch && sx.inkSelected], "aria-label": name, title: name, "aria-pressed": String(hex === swatch),
        })), input("demo-ink-hex", "十六进制色值", draft, (text) => { draft = text; invalid = false }, {
          sx: sx.inkInput, spellcheck: "false", "aria-invalid": String(invalid),
          keydown(event) {
            if (event.isComposing) return unhandled
            if (event.key === "Escape") { draft = hex; invalid = false; return handled }
            if (event.key !== "Enter") return unhandled
            const text = draft.trim()
            if (/^#?(?:[\da-f]{3}|[\da-f]{6})$/i.test(text)) choose(text[0] === "#" ? text : `#${text}`)
            else invalid = true
            return handled
          },
        })),
        h("div", { sx: sx.inkChannels }, ...inkSliders.map((render, index) => h("div", { sx: [common.row, sx.inkChannel] },
          h("span", { "aria-hidden": "true" }, channels[index][1]), render(),
          h("code", { sx: sx.inkChannelValue, "aria-hidden": "true" }, String(Math.round((color.coords[index] ?? 0) * 255))),
        ))),
        status(invalid ? "请输入 3 位或 6 位十六进制色值。" : `封面主色 ${hex}`),
        hint("从色板选色，微调 RGB，或输入色值后按回车。"),
      )
    }
  },
  "image-cropper": (ctx) => {
    // Crop the locally typeset artwork in its own pixels, not an HTML image.
    let crop = initialCrop, sourceX = 0, sourceY = 0, dragX = 0, dragY = 0
    const edge = (zoom: number) => posterWidth * 100 / zoom
    function position(x: number, y: number, zoom = crop.zoom) {
      const size = edge(zoom)
      crop = { x: clamp(x, 0, posterWidth - size), y: clamp(y, 0, posterHeight - size), zoom }
    }
    function zoomBy(delta: number) {
      const zoom = clamp(crop.zoom + delta, 100, 250)
      const inset = (edge(crop.zoom) - edge(zoom)) / 2
      position(crop.x + inset, crop.y + inset, zoom)
    }
    const id = "demo-crop-source"
    const pointer = grab(ctx, id, (event) => {
      const before = crop
      sourceX = before.x; sourceY = before.y
      dragX = event.clientX; dragY = event.clientY
      return () => { crop = before }
    }, (event) => position(sourceX + event.clientX - dragX, sourceY + event.clientY - dragY))
    return () => {
      const { x, y, zoom } = crop, size = edge(zoom)
      const shade = (suffix: string, left: number, top: number, width: number, height: number) => h("div", {
        id: `${id}-${suffix}`, sx: [sx.rect(left, top, width, height), sx.cropShade], "aria-hidden": "true",
      })
      const interior = size - 2, guide = interior / 100
      return stack(
        h("div", { sx: sx.cropLayout },
          h("div", { sx: sx.cropColumn }, h("span", { sx: sx.readout }, "原稿 · 夜航现场"),
            h("div", {
              id, sx: [cropSource, sx.cropSource], tabindex: "0", role: "group", "aria-label": "夜航海报裁剪框",
              "aria-describedby": "demo-crop-help", "data-dragging": String(pointer.active()), ...pointer.events,
              keydown(event) {
                if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return unhandled
                const step = event.shiftKey ? 12 : 4
                switch (event.key) {
                  case "ArrowLeft": position(crop.x - step, crop.y); break
                  case "ArrowRight": position(crop.x + step, crop.y); break
                  case "ArrowUp": position(crop.x, crop.y - step); break
                  case "ArrowDown": position(crop.x, crop.y + step); break
                  case "+": case "=": zoomBy(25); break
                  case "-": zoomBy(-25); break
                  case "Escape": if (!pointer.active()) return unhandled; pointer.stop(true); break
                  default: return unhandled
                }
                return handled
              },
            }, poster(1),
            shade("top", 0, 0, posterWidth, y), shade("bottom", 0, y + size, posterWidth, posterHeight - y - size),
            shade("left", 0, y, x, size), shade("right", x + size, y, posterWidth - x - size, size),
            h("div", { sx: [sx.rect(x, y, size, size), sx.cropFrame], "aria-hidden": "true" },
              h("div", { sx: [sx.rect(guide * 33, 0, guide, interior), sx.cropGuide] }),
              h("div", { sx: [sx.rect(guide * 66, 0, guide, interior), sx.cropGuide] }),
              h("div", { sx: [sx.rect(0, guide * 33, interior, guide), sx.cropGuide] }),
              h("div", { sx: [sx.rect(0, guide * 66, interior, guide), sx.cropGuide] })))),
          h("div", { sx: sx.cropColumn }, h("span", { sx: sx.readout }, "方形裁剪预览"),
            h("div", { id: "demo-crop-preview", sx: cropPreview, role: "img", "aria-label": "裁剪后的夜航现场海报" },
              poster(proofSize / size, -x, -y)))),
        row(button("demo-crop-less", "缩小", () => zoomBy(-25), { disabled: zoom === 100 }),
          button("demo-crop-more", "放大", () => zoomBy(25), { disabled: zoom === 250 }),
          button("demo-crop-reset", "重置裁剪", () => { crop = initialCrop }, { sx: common.plain })),
        status(`缩放 ${zoom}% · 取景 X ${Math.round(x)} / Y ${Math.round(y)} px`),
        h("p", { id: "demo-crop-help", sx: common.hint }, "拖动取景框，或按方向键移动；用 + / − 缩放。"),
      )
    }
  },
  resizable: (ctx) => {
    const instance = resizable({ id: "demo-split-model", orientation: "vertical", defaultLayout: [50, 50] })
    ctx.onDispose(instance.destroy)
    const { api } = instance
    api.internal.setPanels([splitTop, splitBottom], [{ minSize: 30, maxSize: 70 }, { minSize: 30, maxSize: 70 }], splitSpace)
    api.internal.setHandles({ [splitId]: 0 })
    let start = 0
    const pointer = grab(ctx, splitId, (event) => {
      start = event.clientY
      api.internal.startDrag(0, splitId)
    }, (event) => api.internal.dragBy((event.clientY - start) * 100 / splitSpace),
    (canceled) => api.internal.endDrag(undefined, canceled))
    return () => {
      const [top, bottom] = api.getLayout()
      return stack(
        h("div", { sx: sx.card },
          h("section", { id: splitTop, sx: sx.splitPanel(top * splitSpace / 100) },
            h("strong", {}, "音轨 · 夜航排练"),
            h("div", { sx: sx.splitWave, "aria-hidden": "true" },
              ...monitorBands.map((level) => h("div", { sx: sx.meterBand(level) })))),
          h("div", { id: splitId, sx: divider, role: "separator",
            tabindex: "0", "aria-label": "调整音轨和混音笔记的高度", "aria-controls": splitTop,
            "aria-orientation": "horizontal", "aria-valuemin": "30", "aria-valuemax": "70", "aria-valuenow": String(Math.round(top)),
            "data-dragging": String(pointer.active()), ...pointer.events,
            keydown(event) {
              if (event.key === "Escape" && pointer.active()) { pointer.stop(true); return handled }
              if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return unhandled
              const step = event.shiftKey ? 10 : 5
              let next: number
              switch (event.key) {
                case "ArrowUp": next = top - step; break
                case "ArrowDown": next = top + step; break
                case "Home": next = 30; break
                case "End": next = 70; break
                default: return unhandled
              }
              api.resize(splitTop, next, { reason: "step-key" })
              return handled
            },
          }, h("div", { sx: sx.splitGrip, "aria-hidden": "true" })),
          h("section", { id: splitBottom, sx: sx.splitPanel(bottom * splitSpace / 100) },
            h("strong", {}, "混音笔记"),
            h("p", { sx: sx.splitNote }, "第二段人声提高 2 dB。"), h("p", { sx: sx.splitNote }, "尾奏保留旧磁带的底噪。"))),
        status(`音轨 ${Math.round(top)}% · 笔记 ${Math.round(bottom)}%`),
        hint("拖动分隔条，或按上、下方向键分配空间。"),
      )
    }
  },
  "scroll-area": (ctx) => {
    let top = 0, client = logHeight, limit = logs.length * logRow - logHeight
    function scrollTo(next: number) { ctx.scroll(scrollId, Math.round(clamp(next, 0, limit))) }
    return () => {
      const atStart = top <= 1, atEnd = top >= limit - 1
      const first = logs[Math.floor(top / logRow)]
      const last = logs[Math.min(logs.length - 1, Math.ceil((top + client) / logRow) - 1)]
      return stack(
        h("div", { sx: sx.card },
          h("div", { sx: sx.logHead }, h("strong", {}, "桌面客户端发布"), h("span", { sx: sx.readout }, "构建日志")),
          h("div", {
            id: scrollId, sx: logWindow, role: "region", tabindex: "0", "aria-label": "发布日志滚动区域",
            scroll(event) { top = event.top; client = event.clientHeight; limit = Math.max(0, event.scrollHeight - client) },
            keydown(event) {
              if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return unhandled
              switch (event.key) {
                case "ArrowDown": scrollTo(top + logRow); break
                case "ArrowUp": scrollTo(top - logRow); break
                case "PageDown": scrollTo(top + client); break
                case "PageUp": scrollTo(top - client); break
                case "Home": scrollTo(0); break
                case "End": scrollTo(limit); break
                default: return unhandled
              }
              return handled
            },
          }, ...logs.map(([time, message], index) => h("div", { sx: [logEntry, index === logs.length - 1 && sx.logComplete] },
            h("code", { sx: sx.readout }, time), h("span", {}, message))))),
        row(button("demo-scroll-start", "回到开头", () => scrollTo(0), { disabled: atStart }),
          button("demo-scroll-end", "跳到末尾", () => scrollTo(limit), { disabled: atEnd })),
        status(atEnd ? "已到底部 · 14:27 发布完成" : `${atStart ? "日志开头" : `已滚动 ${Math.round(top)} px`} · ${first[0]}–${last[0]}`),
        hint("在日志内用滚轮、滚动条或方向键浏览。"),
      )
    }
  },
  slider: (ctx) => {
    const format = (value: number) => `${value}%`
    const instance = slider({ id: "demo-volume-model", defaultValue: 40, format })
    ctx.onDispose(instance.destroy)
    const { api } = instance
    const render = sliderLane(ctx, "demo-volume", "监听音量", 232, 100,
      () => Number(api.getValue()), (value) => { api.setValue(value) }, 5, format)
    return () => {
      const volume = Number(api.getValue())
      return stack(
        h("section", { sx: sx.paddedCard },
          h("strong", {}, "桌面音频 · 监听输出"),
          h("div", { id: "demo-volume-meter", sx: sx.mixerMeter, "aria-hidden": "true" },
            ...monitorBands.map((level) => h("div", { sx: sx.meterBand(level * volume / 100) }))),
          row(render(), h("code", { sx: sx.mixerValue, "aria-hidden": "true" }, format(volume)))),
        status(volume ? `监听音量 ${format(volume)}` : "监听已静音"),
        hint("点击轨道或拖动把手；方向键微调，Home / End 设为最小或最大。"),
      )
    }
  },
  waterfall: (ctx) => {
    const instance = waterfall({ id: "demo-startup-model", items: trace, range: timeRange,
      format: (time) => `${time} ms`, defaultValue: "startup", defaultExpanded: ["startup"] })
    ctx.onDispose(instance.destroy)
    const { api } = instance
    const all = api.internal.all()
    const [start, end] = timeRange
    const percent = (time: number) => clamp((time - start) * 100 / (end - start), 0, 100)
    const bars = new Map(all.map(({ value, start, duration }) => {
      const offset = percent(start)
      return [value, { offset: sx.timeOffset(offset), bar: sx.timeBar(percent(start + duration) - offset) }] as const
    }))
    return () => {
      const visible = visibleWaterfallRows(trace, api.getExpanded())
      const selected = all.find(({ value }) => value === api.getValue())!
      return stack(
        h("div", { sx: sx.timeline, role: "group", "aria-label": "桌面窗口启动跟踪" },
          h("div", { sx: sx.timeAxis, "aria-hidden": "true" }, ...milestones.map((time) => h("code", {}, `${time}`))),
          ...visible.map(({ item, level }) => {
            const { value, label, children } = item, open = api.isExpanded(value)
            const active = selected.value === value
            const { offset, bar } = bars.get(value)!
            return h("div", { id: `demo-span-${value}`, sx: sx.timeRow, "data-nested": String(level > 1) },
              children && button(`demo-span-toggle-${value}`, open ? "收起" : "展开", () => {
                api.toggle(value)
                if (open && api.internal.ancestors(selected.value).includes(value)) api.setValue(value)
              }, { sx: sx.timeToggle, "aria-label": `${open ? "收起" : "展开"}${label}`, "aria-expanded": String(open) }),
              h("button", { type: "button", id: `demo-span-select-${value}`, sx: [sx.timeSelect, !children && sx.timeUngrouped],
                "aria-pressed": String(active), click: () => { api.setValue(value) } },
                h("span", { sx: [sx.timeLabel, level > 1 && sx.timeNested] }, label),
                h("span", { sx: sx.timeLane, "aria-hidden": "true" },
                  h("span", { sx: offset }), h("span", { sx: [bar, active && sx.timeBarSelected] }))))
          })),
        status(`${selected.label} · ${selected.start}–${selected.start + selected.duration} ms · 耗时 ${selected.duration} ms`),
        hint("展开启动任务以比较子阶段，选择一行查看起止时间。"),
      )
    }
  },
  rating: (ctx) => {
    const instance = rating({ id: "demo-rating-model", max: 5, deselectable: true })
    ctx.onDispose(instance.destroy)
    const { api } = instance
    const starId = (score: number) => `demo-rating-${score}`
    return () => {
      const value = api.getValue() ?? 0
      return stack(
        h("section", { sx: sx.paddedCard },
          h("strong", {}, "夜航现场 · 混音试听"),
          h("p", { sx: sx.reviewPrompt }, "这版混音的人声和伴奏平衡吗？"),
          h("div", { sx: sx.rating, role: "radiogroup", "aria-label": "混音评分" }, ...stars.map((score) => h("button", {
            type: "button", id: starId(score), sx: sx.ratingItem, role: "radio", tabindex: value === score || !value && score === 1 ? "0" : "-1",
            "aria-label": `${score} 星`, "aria-checked": String(value === score), "data-filled": String(value >= score),
            click: () => { api.internal.check(String(score), { reason: "item-press" }) },
            keydown(event) {
              const next = rangeKey(event, score, 1, 5, 1)
              if (next === undefined) return unhandled
              const target = clamp(next, 1, 5)
              api.setValue(target, { reason: "list-navigation" })
              ctx.focus(starId(target))
              return handled
            },
          }, h("span", { sx: sx.star, "aria-hidden": "true" }, value >= score ? "★" : "☆")))),
        ),
        status(value ? `${value} / 5 星 · ${scoreText[value]}` : "尚未评分"),
        button("demo-rating-clear", "清除评分", () => { api.setValue(null); ctx.focus(starId(1)) }, { disabled: value === 0, sx: common.plain }),
      )
    }
  },
} satisfies Record<string, Demo>
