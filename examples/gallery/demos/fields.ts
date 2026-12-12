import { checkbox } from "@ui-sdk/core/checkbox"
import { field } from "@ui-sdk/core/field"
import { input as sdkInput, textarea } from "@ui-sdk/core/input"
import { passwordInput } from "@ui-sdk/core/password-input"
import { radioGroup } from "@ui-sdk/core/radio"
import { fieldsStyles as sx, common } from "../appearance.ts"
import bundledInks from "../inks.json" with { type: "text" }
import { inks, matching } from "../samples.ts"
import { button, h, hint, input, row, stack, status, type Demo } from "./view.ts"

function label(id: string, text: string, click?: () => void) {
  return h("label", { id: `${id}-label`, for: id, sx: sx.clickableLabel, click }, text)
}

function bundledFile(name: string, type: string, asset: unknown) {
  // TypeScript resolves the JSON shape; Bun's text loader embeds the original UTF-8 string.
  const text = asset as string
  let size = 0
  for (let i = 0; i < text.length; i++) {
    const code = text.codePointAt(i)!
    size += code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4
    if (code > 0xffff) i++
  }
  return { name, type, text, size }
}

const catalogFile = bundledFile("inks.json", "application/json", bundledInks)
const layouts = [{ copies: 1, title: "单张排版" }, { copies: 2, title: "双张拼版" }, { copies: 4, title: "四张拼版" }]
const cropCorners = [
  ["tl", sx.cropTopLeft], ["tr", sx.cropTopRight], ["bl", sx.cropBottomLeft], ["br", sx.cropBottomRight],
] as const

export const fields = {
  field: (ctx) => {
    const id = "demo-project-code"
    const definition = { id: "demo-project-field", name: "project-code" }
    const model = field(definition)
    ctx.onDispose(() => model.destroy())
    let value = ""
    let validated = false
    let problem = ""
    const validate = () => {
      validated = true
      problem = !value ? "请输入项目代号。" : /^[a-z][a-z0-9-]{2,19}$/.test(value)
        ? "" : "代号须以小写字母开头，且只能包含小写字母、数字或连字符，共 3–20 位。"
      model.setOptions({ ...definition, invalid: !!problem })
    }
    return () => {
      const invalid = model.api.invalid()
      return stack(
        label(id, "项目代号（必填）"),
        input(id, "项目代号", value, (next) => {
          value = next
          if (validated) validate()
        }, {
          sx: sx.invalid, name: definition.name, placeholder: "例如 poster-2026", required: true,
          "aria-invalid": String(invalid),
          "aria-describedby": invalid ? "demo-project-help demo-status" : "demo-project-help",
          keydown: ({ key, isComposing }) => {
            if (key !== "Enter" || isComposing) return { handled: false }
            validate()
            return { preventDefault: true }
          },
        }),
        h("p", { id: "demo-project-help", sx: common.hint }, "用于输出文件名，填写后可校验格式。"),
        row(button("demo-project-check", "校验代号", validate, { sx: common.filled })),
        h("div", { id: "demo-project-result", "data-invalid": String(invalid) },
          status(problem || (validated ? `输出文件名：${value}.pdf` : "尚未校验代号。"), invalid && sx.errorStatus),
        ),
      )
    }
  },
  "file-input": (ctx) => {
    let picking = false
    let selected = false
    const close = () => {
      picking = false
      ctx.focus("demo-file-choose")
    }
    return () => stack(
      hint("从随应用打包的文件中选取一份并预览。不会访问设备上的其他文件。"),
      row(
        button("demo-file-choose", "选择内置文件", () => { picking = !picking }, {
          sx: common.filled, "aria-expanded": String(picking), "aria-controls": picking ? "demo-file-picker" : undefined,
        }),
        selected && button("demo-file-remove", "移除文件", () => {
          selected = false
          close()
        }, { sx: common.plain }),
      ),
      picking && h("div", {
        id: "demo-file-picker", sx: common.row, role: "group", "aria-label": "内置文件",
        keydown: ({ key }) => {
          if (key !== "Escape") return { handled: false }
          close()
          return { preventDefault: true }
        },
      }, button("demo-file-inks", catalogFile.name, () => {
        selected = true
        close()
      }, { "aria-pressed": String(selected) })),
      status(selected ? `${catalogFile.name} · ${catalogFile.type} · ${catalogFile.size} 字节` : "未选择文件。"),
      selected && h("pre", { id: "demo-file-preview", sx: sx.filePreview, tabindex: "0", "aria-label": "文件内容" }, catalogFile.text),
    )
  },
  input: (ctx) => {
    const id = "demo-ink-query"
    const model = sdkInput({ id })
    ctx.onDispose(() => model.destroy())
    return () => {
      const value = model.api.getValue()
      const results = matching(value, false)
      return stack(
        label(id, "查找印刷色"),
        row(
          input(id, "查找印刷色", value, (next) => { model.api.setValue(next, { reason: "input-change" }) }, {
            placeholder: "输入色名或色值", sx: sx.inline, "aria-controls": "demo-ink-results",
          }),
          button("demo-ink-clear", "清空", () => { model.api.clear(); ctx.focus(id) }, { disabled: !value }),
        ),
        status(results.length ? `找到 ${results.length} 种颜色${results.length > 4 ? "，显示前 4 种" : ""}。` : "未找到颜色，请换一个关键词。"),
        h("ul", { id: "demo-ink-results", sx: sx.inkList }, ...results.slice(0, 4).map(({ name, hex }) =>
          h("li", { id: `demo-ink-${hex.slice(1)}`, sx: sx.inkResult },
            h("span", { sx: sx.swatch(hex), "aria-hidden": "true" }),
            h("span", {}, name), h("code", { sx: sx.inkHex }, hex),
          ),
        )),
      )
    }
  },
  label: () => {
    const id = "demo-label-title"
    let focused = false
    let title = ""
    return () => stack(
      label(id, "校样标题"),
      input(id, "校样标题", title, (next) => { title = next }, {
        placeholder: "例如 茶馆活动海报", "aria-label": undefined, "aria-describedby": "demo-label-help",
        focus: () => { focused = true }, blur: () => { focused = false },
      }),
      h("p", { id: "demo-label-help", sx: common.hint }, "点击标签「校样标题」，光标就会进入对应的输入框。"),
      status(focused ? "已聚焦校样标题输入框。" : "校样标题输入框未聚焦。"),
      h("p", { id: "demo-label-preview", sx: sx.proofTitle }, title.trim() || "未命名校样"),
    )
  },
  "password-input": (ctx) => {
    const id = "demo-example-password"
    const model = passwordInput({ id, defaultValue: "Proof-024", autoComplete: "off" })
    ctx.onDispose(() => model.destroy())
    return () => {
      const visible = model.api.isVisible()
      const value = model.api.getValue()
      return stack(
        label(id, "校样访问码（示例）"),
        row(
          h("div", { sx: sx.passwordShell },
            input(id, "校样访问码", value, (next) => {
              model.api.setValue(next.replace(/[^ -~]/g, "").slice(0, 24), { reason: "input-change" })
            }, {
              type: visible ? "text" : "password", autocomplete: "off", placeholder: "",
              sx: [sx.passwordText, !visible && sx.passwordHidden],
              "data-revealed": String(visible), "aria-describedby": "demo-password-help",
            }),
            // Blitz does not mask password glyphs; keep native editing and paint only bullets.
            !visible && h("code", { id: "demo-password-mask", sx: [sx.passwordMask, sx.passwordText], "aria-hidden": "true" }, "•".repeat(value.length)),
          ),
          button("demo-password-toggle", visible ? "隐藏访问码" : "显示访问码", () => {
            model.api.toggleVisible({ reason: "toggle-press" })
          }, { "aria-controls": id }),
        ),
        h("p", { id: "demo-password-help", sx: common.hint }, "仅用于演示，请勿输入真实密码。可输入最多 24 个英文字母、数字或英文符号。"),
        status(`访问码${visible ? "可见" : "已遮盖"}，共 ${value.length} 位。`),
      )
    }
  },
  textarea: (ctx) => {
    const id = "demo-proof-notes"
    const model = textarea({ id })
    ctx.onDispose(() => model.destroy())
    let preview = ""
    return () => {
      const value = model.api.getValue()
      let count = 0
      let lines = value ? 1 : 0
      for (const char of value) {
        if (char === "\n") lines++
        else count++
      }
      return stack(
        // Blitz's label default only associates input elements, not textareas.
        label(id, "校样修改意见", () => ctx.focus(id)),
        h("textarea", {
          id, rows: "4", value, sx: sx.textarea, placeholder: "每行写一条意见，例如：页脚向上移 2 毫米",
          "aria-describedby": "demo-notes-help", input: (next) => { model.api.setValue(next, { reason: "input-change" }) },
        }),
        h("p", { id: "demo-notes-help", sx: common.hint }, "按 Enter 换行；更新预览后可继续编辑。"),
        row(
          button("demo-notes-apply", "更新预览", () => { preview = model.api.getValue() }, { sx: common.filled, disabled: !value.trim() }),
          status(`${lines} 行 · ${count} 字`),
        ),
        preview && h("pre", { id: "demo-notes-preview", sx: sx.notesPreview, "aria-label": "意见预览" }, preview),
      )
    }
  },
  checkbox: (ctx) => {
    const marks = checkbox({ id: "demo-proof-marks", defaultChecked: true })
    const strip = checkbox({ id: "demo-proof-strip", defaultChecked: false })
    ctx.onDispose(() => { marks.destroy(); strip.destroy() })
    return () => {
      const showMarks = marks.api.getChecked() === true
      const showStrip = strip.api.getChecked() === true
      return stack(
        hint("选择 PDF 校样附带的印前标识，可同时启用两项。"),
        h("div", { sx: common.row, role: "group", "aria-label": "印前标识" },
          ...([[marks, "裁切标记", showMarks], [strip, "校样色条", showStrip]] as const).map(([model, title, checked]) =>
            h("label", { id: `${model.id}-label`, for: model.id, sx: sx.option, "data-checked": String(checked) },
              h("input", {
                id: model.id, type: "checkbox", name: "proof-options", value: model.id, checked, sx: sx.nativeChoice,
                change: ({ checked: next }) => { model.api.setChecked(next, { reason: "press" }) },
                keydown: ({ key, repeat }) => {
                  if (key !== " ") return { handled: false }
                  if (!repeat) model.api.setChecked(model.api.getChecked() !== true, { reason: "press" })
                  return { preventDefault: true }
                },
              }), title,
            ),
          ),
        ),
        h("div", { sx: sx.printPreview, "aria-hidden": "true" },
          h("div", { sx: sx.proofPage }, "海报校样",
            ...(showMarks ? cropCorners.map(([corner, mark]) =>
              h("span", { id: `demo-proof-mark-${corner}`, sx: mark }),
            ) : []),
          ),
          showStrip && h("div", { id: "demo-proof-strip-preview", sx: sx.proofStrip },
            ...inks.slice(0, 8).map(({ hex }) => h("span", { sx: sx.stripInk(hex) })),
          ),
        ),
        status(`导出包含：${showMarks && showStrip ? "裁切标记、校样色条" : showMarks ? "裁切标记" : showStrip ? "校样色条" : "无附加标识"}。`),
      )
    }
  },
  radio: (ctx) => {
    const model = radioGroup({ id: "demo-print-layout", defaultValue: "1" })
    ctx.onDispose(() => model.destroy())
    const idFor = (copies: number) => `demo-layout-${copies}`
    return () => {
      const copies = Number(model.api.getValue())
      return stack(
        h("p", { id: "demo-print-layout-label", sx: sx.label }, "每版排多少张传单？"),
        h("div", { id: model.id, sx: common.row, role: "radiogroup", "aria-labelledby": "demo-print-layout-label" },
          ...layouts.map(({ copies: amount, title }, index) => {
            const id = idFor(amount)
            const checked = amount === copies
            return h("label", { id: `${id}-label`, for: id, sx: sx.option, "data-checked": String(checked) },
              h("input", {
                id, type: "radio", name: "print-layout", value: String(amount), checked, tabindex: checked ? "0" : "-1",
                sx: [sx.nativeChoice, sx.radio],
                change: ({ checked: next, value }) => { if (next) model.api.setValue(value, { reason: "item-press" }) },
                keydown: ({ key }) => {
                  const step = key === "ArrowRight" || key === "ArrowDown" ? 1 : key === "ArrowLeft" || key === "ArrowUp" ? -1 : 0
                  if (!step) return { handled: false }
                  const next = layouts[(index + step + layouts.length) % layouts.length].copies
                  model.api.setValue(String(next), { reason: "list-navigation" })
                  ctx.focus(idFor(next))
                  return { preventDefault: true }
                },
              }), title,
            )
          }),
        ),
        h("div", { sx: [sx.sheet, copies === 1 && sx.singleSheet], "aria-hidden": "true" },
          ...Array.from({ length: copies }, (_, index) => h("span", { id: `demo-layout-cell-${index + 1}`, sx: sx.sheetCell }, `传单 ${index + 1}`)),
        ),
        status(`每版 ${copies} 张 · 印 24 张需要 ${Math.ceil(24 / copies)} 版。`),
      )
    }
  },
} satisfies Record<string, Demo>
