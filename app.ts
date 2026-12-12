import * as Schema from "effect/Schema"
import * as Component from "../../ui/packages/ui/src/Component.ts"
import * as Renderer from "../../ui/packages/ui/src/Renderer.ts"
import { blitz, start } from "./adapters/effect.ts"

const Counter = Component.define({
  name: "Counter",
  model: Schema.Number,
  message: Schema.Literal("Increment"),
  elements: blitz
}).make({
  init: () => 0,
  update: ($) => $.model + 1,
  view: (h, count) => h.el("button")
    .attr("id", "increment")
    .attr("type", "button")
    .attr("style", "margin: 24px; min-width: 144px; padding: 12px 20px; border: 1px solid #164e63; border-radius: 6px; background: #155e75; color: white; font: 600 18px sans-serif; font-variant-numeric: tabular-nums;")
    .on("click", () => "Increment")
    .children(`Count: ${count}`)
})

start((root) => Renderer.mount(Counter, {}, root))
