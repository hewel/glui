import { calendar, type CalendarApi, type CalendarState } from "@ui-sdk/core/calendar"
import { addDays, addMonths, clampDate, daysBetween, daysInMonth, endOfWeek, isISODate, monthGrid, startOfWeek } from "@ui-sdk/core/date"
import { dateInput } from "@ui-sdk/core/date-input"
import { datePicker } from "@ui-sdk/core/date-picker"
import { clamp, stepBy, stepFromKey, type NumberMove } from "@ui-sdk/core/number"
import { otpInput } from "@ui-sdk/core/otp-input"
import { timeInput } from "@ui-sdk/core/time-input"
import { datesStyles as sx, common } from "../appearance.ts"
import { button, h, hint, input, row, stack, status, type Context, type Demo, type Props } from "./view.ts"

const handled = { preventDefault: true }
const unhandled = { handled: false }
const pad2 = (value: number) => String(value).padStart(2, "0")

// Accept the full-width ASCII characters emitted by Chinese input methods.
function foldWidth(text: string) {
  return text.replace(/[\uff01-\uff5e]/g, (char) => String.fromCharCode(char.charCodeAt(0) - 0xfee0))
}

const firstDate = "2026-12-01"
const lastDate = "2027-03-31"
const closedDate = "2027-01-08"
const calendarOptions = {
  defaultMonth: "2026-12", min: firstDate, max: lastDate, weekStartsOn: 1,
} as const
const weekdays = ["一", "二", "三", "四", "五", "六", "日"]
type CalendarModel = {
  get(): CalendarState
  api: Pick<CalendarApi, "previous" | "next" | "setMonth"> & { internal: Pick<CalendarApi["internal"], "press"> }
}

function calendarGrid(ctx: Context, model: CalendarModel, prefix: string, onPick?: (date: string) => void) {
  const dayId = (date: string) => `demo-${prefix}-${date}`
  let focused = `${model.get().month}-01`
  let cachedMonth = ""
  let weeks: string[][] = []
  const reveal = (date: string) => {
    focused = date
    model.api.setMonth(date.slice(0, 7))
    ctx.focus(dayId(date))
  }
  const focusDefault = () => {
    const { month, value } = model.get()
    const preferred = Array.isArray(value) ? value[0] : value
    const date = preferred?.startsWith(month) ? preferred : `${month}-01`
    focused = date
    ctx.focus(dayId(date))
  }
  function page(direction: -1 | 1) {
    const changed = direction < 0 ? model.api.previous() : model.api.next()
    if (!changed) return
    focused = `${model.get().month}-01`
    // The page control becomes disabled on the terminal month.
    if (model.get().month === (direction < 0 ? firstDate : lastDate).slice(0, 7)) focusDefault()
  }
  const keydown = (date: string): Props["keydown"] => (event) => {
    if (event.isComposing || event.altKey || event.ctrlKey || event.metaKey) return unhandled
    let next: string
    switch (event.key) {
      case "ArrowLeft": next = addDays(date, -1); break
      case "ArrowRight": next = addDays(date, 1); break
      case "ArrowUp": next = addDays(date, -7); break
      case "ArrowDown": next = addDays(date, 7); break
      case "Home": next = startOfWeek(date, 1); break
      case "End": next = endOfWeek(date, 1); break
      case "PageUp": next = addMonths(date, event.shiftKey ? -12 : -1); break
      case "PageDown": next = addMonths(date, event.shiftKey ? 12 : 1); break
      default: return unhandled
    }
    reveal(clampDate(next, firstDate, lastDate))
    return handled
  }
  return {
    focusDefault,
    render() {
      const { month, value, anchor, mode } = model.get()
      if (cachedMonth !== month) {
        cachedMonth = month
        weeks = monthGrid(`${month}-01`, { weekStartsOn: 1 })
      }
      const heading = `demo-${prefix}-month`
      const range = anchor ? [anchor, anchor] : Array.isArray(value) ? value : null
      const tabStop = focused.startsWith(month) ? focused : `${month}-01`
      return h("div", { id: `demo-${prefix}-grid-panel`, sx: sx.panel },
        h("div", { sx: sx.monthBar },
          button(`demo-${prefix}-previous`, "上个月", () => page(-1), { disabled: month === firstDate.slice(0, 7) }),
          h("strong", { id: heading, sx: sx.label, "aria-live": "polite" }, `${month.slice(0, 4)}年${Number(month.slice(5))}月`),
          button(`demo-${prefix}-next`, "下个月", () => page(1), { disabled: month === lastDate.slice(0, 7) })),
        h("div", { role: "grid", "aria-labelledby": heading, "aria-multiselectable": mode === "range" ? "true" : undefined },
          h("div", { id: `demo-${prefix}-weekdays`, role: "row", sx: sx.week },
            ...weekdays.map((day) => h("span", { role: "columnheader", sx: sx.weekday, "aria-label": `星期${day}` }, day))),
          ...weeks.map((week, index) => h("div", { id: `demo-${prefix}-week-${index}`, role: "row", sx: sx.week },
            ...week.map((date) => {
              if (!date.startsWith(month)) return h("span", { id: dayId(date), role: "gridcell" })
              const selected = range ? date >= range[0] && date <= range[1] : date === value
              const maintenance = mode === "range" && date === closedDate
              const crossesClosure = mode === "range" && anchor !== null && (
                (date < closedDate && anchor > closedDate) || (anchor < closedDate && date > closedDate))
              const disabled = maintenance || crossesClosure
              const day = String(Number(date.slice(8)))
              return h("div", { id: `${dayId(date)}-cell`, role: "gridcell", "aria-selected": String(selected) },
                h("button", {
                  type: "button",
                  id: dayId(date),
                  sx: [common.plain, sx.day, selected && sx.selectedDay, sx.disabledDay],
                  "aria-label": `${date}${maintenance ? "，维护停订" : crossesClosure ? "，区间包含停订日" : ""}`,
                  "aria-disabled": disabled ? "true" : undefined,
                  "data-maintenance": maintenance ? "true" : undefined,
                  tabindex: tabStop === date ? "0" : "-1",
                  click: () => {
                    focused = date
                    if (disabled) return
                    model.api.internal.press({ value: date }, undefined, undefined)
                    onPick?.(date)
                  },
                  focus: () => { focused = date },
                  keydown: keydown(date),
                }, maintenance ? h("span", { sx: sx.maintenance }, day, h("span", { sx: sx.strike, "aria-hidden": "true" })) : day))
            })))))
    },
  }
}

const dateSegments = [
  { id: "year", label: "年", placeholder: "YYYY", min: 1, max: 9999 },
  { id: "month", label: "月", placeholder: "MM", min: 1, max: 12 },
  { id: "day", label: "日", placeholder: "DD", min: 1, max: 31 },
] as const
const timeSegments = [
  { id: "hour", label: "时", placeholder: "HH", min: 0, max: 23 },
  { id: "minute", label: "分", placeholder: "MM", min: 0, max: 59 },
  { id: "second", label: "秒", placeholder: "SS", min: 0, max: 59 },
] as const

function segmentedInput(ctx: Context, kind: "date" | "time") {
  const isDate = kind === "date"
  const segments = isDate ? dateSegments : timeSegments
  const id = `demo-${kind}`
  const model = isDate ? dateInput({ id, hourCycle: 24 }) : timeInput({ id, hourCycle: 24, granularity: "second" })
  ctx.onDispose(() => model.destroy())
  const parts = ["", "", ""]
  let invalid = false
  const fieldId = (index: number) => `${id}-${segments[index].id}`
  function update() {
    const complete = parts.every((part, i) => part !== "" && (segments[i].id !== "year" || part.length === 4))
    const value = complete ? parts.map((part, i) => part.padStart(segments[i].placeholder.length, "0")).join(isDate ? "-" : ":") : null
    invalid = !model.api.setValue(value)
    if (invalid) model.api.clear()
  }
  function maximum(index: number) {
    if (isDate && index === 2 && parts[0].length === 4 && Number(parts[0]) > 0) {
      return daysInMonth(Number(parts[0]), Number(parts[1])) || segments[index].max
    }
    return segments[index].max
  }
  const keydown = (index: number): Props["keydown"] => (event) => {
    if (event.isComposing || event.ctrlKey || event.metaKey) return unhandled
    const { key } = event
    if (event.altKey && (key === "ArrowLeft" || key === "ArrowRight")) {
      const next = index + (key === "ArrowRight" ? 1 : -1)
      if (next >= 0 && next < segments.length) ctx.focus(fieldId(next))
      return handled
    }
    if (event.altKey || (key !== "ArrowUp" && key !== "ArrowDown")) return unhandled
    const { min, placeholder } = segments[index]
    const max = maximum(index)
    const delta = key === "ArrowUp" ? 1 : -1
    const value = parts[index] ? clamp(Number(parts[index]) + delta, min, max) : delta > 0 ? min : max
    parts[index] = String(value).padStart(placeholder.length, "0")
    if (isDate && index < 2 && Number(parts[2]) > maximum(2)) parts[2] = pad2(maximum(2))
    update()
    return handled
  }
  return () => {
    const value = model.api.getValue()
    const message = invalid
      ? isDate ? "该日期不存在。请检查月份与日数。" : "小时须在 00–23 之间，分和秒须在 00–59 之间。"
      : value ? isDate ? `归档保留至 ${value}（含当天）。` : `每日备份于北京时间 ${value} 开始。`
      : isDate ? "填写完整日期后可预览保留期限。" : "填写完整时间后可预览每日计划。"
    return stack(
      h("strong", { id: `${id}-label` }, isDate ? "归档保留期限" : "每日备份时间"),
      h("div", { sx: sx.segments, role: "group", "aria-labelledby": `${id}-label` },
        ...segments.map((segment, i) => h("label", { id: `${fieldId(i)}-label`, sx: [sx.segment, i === 0 && sx.firstSegment] },
          h("span", {}, segment.label),
          input(fieldId(i), segment.label, parts[i], (text) => {
            parts[i] = foldWidth(text).replace(/\D/g, "").slice(0, segment.placeholder.length)
            update()
            if (parts[i].length === segment.placeholder.length && i < segments.length - 1) ctx.focus(fieldId(i + 1))
          }, {
            sx: [sx.centered, sx.invalid],
            placeholder: segment.placeholder, inputmode: "numeric", "aria-describedby": "demo-status",
            "aria-invalid": String(invalid), keydown: keydown(i),
          })))),
      hint("输入数字，或按上下方向键调整当前一段。用 Tab 或 Alt 加左右方向键切换段落。"),
      status(message))
  }
}

export const dates = {
  calendar: (ctx) => {
    const model = calendar({ id: "demo-calendar", ...calendarOptions, mode: "range", unavailable: closedDate })
    ctx.onDispose(() => model.destroy())
    const grid = calendarGrid(ctx, model, "calendar")
    return () => {
      const { anchor, value } = model.get()
      return stack(
        hint("选择会议室使用区间。1 月 8 日维护，不可预约。"),
        grid.render(),
        status(anchor ? `起始日 ${anchor}；请选择另一端，选择同一天可预约一天。`
          : Array.isArray(value) ? `会议室预约：${value[0]} 至 ${value[1]}（${daysBetween(value[0], value[1]) + 1} 天）。`
          : "尚未选择使用日期。"))
    }
  },
  "date-input": (ctx) => segmentedInput(ctx, "date"),
  "date-picker": (ctx) => {
    const triggerId = "demo-picker-trigger"
    const model = datePicker({ id: "demo-picker", ...calendarOptions })
    ctx.onDispose(() => model.destroy())
    let draft = ""
    let invalid = false
    const selected = () => {
      const value = model.api.getValue()
      return typeof value === "string" ? value : ""
    }
    const grid = calendarGrid(ctx, model, "picker", (date) => {
      draft = date
      invalid = false
      ctx.focus(triggerId)
    })
    const close = (restoreFocus: boolean) => {
      model.api.close()
      if (restoreFocus) ctx.focus(triggerId)
    }
    const open = () => {
      if (model.api.setOpen(true)) grid.focusDefault()
    }
    const commit = () => {
      const value = foldWidth(draft).trim()
      invalid = value !== "" && (!isISODate(value) || value < firstDate || value > lastDate)
      if (invalid) return false
      if (value) model.api.setValue(value, { reason: "input-commit" })
      else model.api.clear()
      draft = selected()
      return true
    }
    return () => stack(
      h("label", { for: "demo-picker-input", sx: sx.label }, "报表导出日期"),
      hint("输入 YYYY-MM-DD，或从日历选择 2026-12-01 至 2027-03-31 的日期。"),
      h("div", {
        sx: sx.picker, id: "demo-picker-anchor",
        focusout: ({ relatedTargetInside }) => {
          if (model.api.isOpen() && !relatedTargetInside) close(false)
        },
        keydown: (event) => {
          if (!event.isComposing && event.key === "Escape" && model.api.isOpen()) {
            close(true)
            return handled
          }
          return unhandled
        },
      },
      h("div", { sx: sx.inline },
        input("demo-picker-input", "报表导出日期", draft, (text) => { draft = text; invalid = false }, {
          sx: [sx.inlineInput, sx.invalid],
          placeholder: "YYYY-MM-DD", "aria-invalid": String(invalid), "aria-describedby": "demo-status",
          blur: () => { commit() },
          keydown: (event) => {
            if (event.isComposing) return unhandled
            if (event.key === "Enter") {
              if (commit() && model.api.isOpen()) close(false)
              return handled
            }
            if (event.key === "ArrowDown" && event.altKey) { open(); return handled }
            return unhandled
          },
        }),
        button(triggerId, model.api.isOpen() ? "关闭日历" : "打开日历", () => model.api.isOpen() ? close(true) : open(), {
          sx: sx.inlineButton,
          "aria-haspopup": "dialog", "aria-expanded": String(model.api.isOpen()),
          "aria-controls": model.api.isOpen() ? "demo-picker-popup" : undefined,
          keydown: (event) => {
            if (event.isComposing || event.key !== "ArrowDown") return unhandled
            if (model.api.isOpen()) grid.focusDefault()
            else open()
            return handled
          },
        })),
      model.api.isOpen() && h("div", { id: "demo-picker-popup", sx: sx.popup, role: "dialog", "aria-label": "选择报表导出日期" }, grid.render())),
      status(invalid ? "请输入范围内的有效日期（YYYY-MM-DD）。"
        : selected() ? `将导出 ${selected()} 的报表。` : "尚未选择报表日期。"))
  },
  "time-input": (ctx) => segmentedInput(ctx, "time"),
  "number-input": () => {
    const range = { min: 0.5, max: 10, step: 0.5, largeStep: 2 }
    let draft = ""
    let amount: number | null = null
    let invalid = false
    function parse(text: string) {
      const value = foldWidth(text).trim()
      if (!/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)$/.test(value)) return null
      const parsed = Number(value)
      return Number.isFinite(parsed) ? parsed : null
    }
    function set(value: number | null) {
      amount = value
      draft = value === null ? "" : String(value)
      invalid = false
    }
    function commit() {
      if (!draft.trim()) return set(null)
      const value = parse(draft)
      if (value === null) { invalid = true; return }
      const nearest = Math.round((clamp(value, range.min, range.max) - range.min) / range.step)
      set(range.min + nearest * range.step)
    }
    function move(change: NumberMove) {
      set(stepBy(parse(draft) ?? amount ?? 0, change, range))
    }
    const atBound = (bound: number) => {
      const value = parse(draft) ?? amount
      return bound === range.min ? value !== null && value <= bound : value !== null && value >= bound
    }
    return () => stack(
      h("label", { for: "demo-number-input", sx: sx.label }, "录音降噪强度"),
      h("div", { id: "demo-number-group", sx: sx.inline },
        button("demo-number-decrement", "减少", () => move({ direction: -1, size: "step" }), { sx: sx.inlineButton, disabled: atBound(range.min) }),
        input("demo-number-input", "录音降噪强度", draft, (text) => { draft = text; invalid = false }, {
          sx: [sx.inlineInput, sx.centered, sx.invalid],
          role: "spinbutton", inputmode: "decimal", placeholder: "0.5–10", "aria-invalid": String(invalid),
          "aria-valuemin": String(range.min), "aria-valuemax": String(range.max),
          "aria-valuenow": amount === null ? undefined : String(amount), "aria-describedby": "demo-status",
          blur: commit,
          keydown: (event) => {
            if (event.isComposing || event.ctrlKey || event.metaKey || event.altKey) return unhandled
            if (event.key === "Enter") { commit(); return handled }
            const change = stepFromKey(event, { arrows: "vertical" })
            if (!change) return unhandled
            move(change)
            return handled
          },
        }),
        button("demo-number-increment", "增加", () => move({ direction: 1, size: "step" }), { sx: sx.inlineButton, disabled: atBound(range.max) })),
      hint("范围 0.5–10 dB，步长 0.5 dB。输入后按回车确认，或按上下方向键调整。"),
      status(invalid ? "请输入数字，例如 2.5。" : amount === null ? "尚未设置降噪强度。" : `降噪强度设为 ${amount} dB。`))
  },
  "otp-input": (ctx) => {
    const sample = "481926"
    const model = otpInput({ id: "demo-otp", maxLength: sample.length })
    ctx.onDispose(() => model.destroy())
    const cells = Array<string>(sample.length).fill("")
    const fieldId = (index: number) => `demo-otp-${index + 1}`
    let result: "correct" | "incorrect" | null = null
    const sync = () => {
      result = null
      model.api.setValue(cells.join(""), { reason: "input-change" })
    }
    const verify = () => {
      const value = model.api.getValue()
      if (value.length === cells.length) result = value === sample ? "correct" : "incorrect"
    }
    const keydown = (i: number): Props["keydown"] => (event) => {
      if (event.isComposing || event.ctrlKey || event.metaKey || event.altKey) return unhandled
      let next: number
      switch (event.key) {
        case "Enter": verify(); return handled
        case "ArrowLeft": next = i - 1; break
        case "ArrowRight": next = i + 1; break
        case "Backspace":
          if (cells[i] || i === 0) return unhandled
          next = i - 1
          cells[next] = ""
          sync()
          break
        default: return unhandled
      }
      if (next >= 0 && next < cells.length) ctx.focus(fieldId(next))
      return handled
    }
    return () => {
      const length = model.api.getValue().length
      return stack(
        h("strong", { id: "demo-otp-label" }, "设备配对验证码"),
        hint(`试用验证码：${sample}。可逐格输入，也可粘贴完整六位。`),
        h("div", { id: "demo-otp-slots", sx: sx.otp, role: "group", "aria-labelledby": "demo-otp-label" },
          ...cells.map((value, i) => input(fieldId(i), `第 ${i + 1} 位验证码`, value, (text) => {
            const ascii = foldWidth(text)
            const code = ascii.replace(/\D/g, "")
            if (!code) {
              if (!text) { cells[i] = ""; sync() }
              return
            }
            // Native input events contain the field, not the inserted text.
            if (value === code && ascii !== code) return
            const added = value && code.length > 1
              ? code.startsWith(value) ? code.slice(1) : code.endsWith(value) ? code.slice(0, -1) : code
              : code
            const start = added.length >= cells.length ? 0 : i
            const count = Math.min(added.length, cells.length - start)
            for (let offset = 0; offset < count; offset++) cells[start + offset] = added[offset]
            sync()
            ctx.focus(fieldId(Math.min(start + count, cells.length - 1)))
          }, {
            sx: [sx.otpSlot, sx.invalid, i === 3 && sx.otpGap],
            placeholder: "", inputmode: "numeric", "aria-invalid": String(result === "incorrect"), keydown: keydown(i),
          }))),
        row(
          button("demo-otp-verify", "校验", verify, { sx: common.filled, disabled: length !== cells.length }),
          button("demo-otp-clear", "清空", () => { cells.fill(""); sync(); ctx.focus(fieldId(0)) }, { disabled: length === 0 })),
        status(result === "correct" ? "验证码校验通过。" : result === "incorrect" ? "验证码不匹配，请检查后重试。"
          : length === cells.length ? "六位验证码已填完，可以校验。" : `已填写 ${length} / ${cells.length} 位。`))
    }
  },
} satisfies Record<string, Demo>
