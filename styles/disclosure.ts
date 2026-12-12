import * as Schema from "effect/Schema"
import * as Component from "../../../ui/packages/ui/src/Component.ts"
import * as Renderer from "../../../ui/packages/ui/src/Renderer.ts"
import { blitz, start } from "../adapters/effect.ts"
import { probeAttrs, type StaticStyle } from "./appearance.ts"

declare const FIXTURE_STYLE_VALUES: Record<StaticStyle, readonly ["class" | "blitz:style-id", string]>

const Disclosure = Component.define({
  name: "Disclosure",
  model: Schema.Boolean,
  message: Schema.Literal("Toggle"),
  elements: blitz
}).make({
  init: () => false,
  update: ($) => !$.model,
  parts: (p, open) => {
    const state = open ? "open" : "closed"
    return {
      open,
      trigger: p.part((b) => b
        .attrs({ type: "button", "aria-expanded": `${open}`, "aria-controls": "style-panel", "data-state": state })
        .on("click", "Toggle")),
      panel: p.part((b) => b
        .attr("id", "style-panel")
        .attr("hidden", open ? undefined : "")
        .attr("data-state", state))
    }
  }
})

const Model = Schema.Struct({
  dark: Schema.Boolean,
  padding: Schema.Literals(["base", "local", "unset"]),
  fixed: Schema.Boolean,
  width: Schema.Number,
  emphasis: Schema.Boolean
})
const Message = Schema.Literals(["Theme", "Padding", "Width", "Grow", "Emphasis", "Unset"])
const controls = [
  ["theme", "Toggle theme", "Theme"],
  ["padding", "Override padding", "Padding"],
  ["width", "Toggle fixed width", "Width"],
  ["grow", "Change variable width", "Grow"],
  ["class", "Emphasize text", "Emphasis"],
  ["unset", "Unset padding", "Unset"]
] as const
const rows = Array.from({ length: 16 }, (_, i) => [`style-row-${i}`, `Sample ${i + 1}`] as const)

const Fixture = Component.define({
  name: "StyleFixture",
  model: Model,
  message: Message,
  elements: blitz
}).make({
  init: (): typeof Model.Type => ({ dark: false, padding: "base", fixed: false, width: 224, emphasis: false }),
  update: ({ model }, message) => {
    switch (message) {
      case "Theme": return { ...model, dark: !model.dark }
      case "Padding": return { ...model, padding: model.padding === "local" ? "base" : "local" }
      case "Width": return { ...model, fixed: !model.fixed }
      case "Grow": return model.fixed ? model : { ...model, width: model.width === 224 ? 240 : 224 }
      case "Emphasis": return { ...model, emphasis: !model.emphasis }
      case "Unset": return { ...model, padding: model.padding === "unset" ? "base" : "unset" }
    }
  },
  view: (h, model) => {
    const classes = FIXTURE_STYLE_VALUES
    return h.el("section")
      .attr("id", "style-root")
      .attr(...classes.root)
      .attr("data-theme", model.dark ? "dark" : "light")
      .children(
        h.el("h1", "Disclosure styles").attr(...classes.title),
        Disclosure(h, {
          key: "disclosure",
          view: (disclosure) => h.el("div",
            h.el("button")
              .pipe(disclosure.trigger)
              .attr("id", "style-trigger")
              .attr(...classes.trigger)
              .children("Inspect detail", h.el("span", disclosure.open ? "Open" : "Closed").attr("aria-hidden", "true")),
            h.el("div")
              .pipe(disclosure.panel)
              .attr(...classes.panel)
              .children(
                h.el("div", "Layout and theme sample")
                  .attr("id", "style-probe")
                  .attrs(probeAttrs(model.fixed ? undefined : model.width, model.padding, model.emphasis)),
                h.el("ul", rows.map(([id, text]) => h.el("li", text).attr("id", id).attr(...classes.row)))
                  .attr(...classes.samples)
              )
          )
        }),
        h.el("div", controls.map(([id, label, message]) => h.el("button", label)
          .attr("id", `style-${id}`)
          .attr("type", "button")
          .attr("aria-pressed", message === "Theme" ? `${model.dark}`
            : message === "Padding" ? `${model.padding === "local"}`
            : message === "Width" ? `${model.fixed}`
            : message === "Emphasis" ? `${model.emphasis}`
            : message === "Unset" ? `${model.padding === "unset"}`
            : undefined)
          .attr("disabled", message === "Grow" && model.fixed ? "" : undefined)
          .attr(...classes.button)
          .on("click", message)))
          .attr(...classes.controls)
      )
  }
})

start((root) => Renderer.mount(Fixture, {}, root))
