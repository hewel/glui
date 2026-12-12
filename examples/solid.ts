import { createSignal } from "solid-js"
import { h, start } from "../adapters/solid.ts"

start(() => {
  const [count, setCount] = createSignal(0)
  return h("button", {
    id: "increment",
    type: "button",
    style: "margin: 24px; min-width: 144px; padding: 12px 20px; border: 1px solid #164e63; border-radius: 6px; background: #155e75; color: white; font: 600 18px sans-serif; font-variant-numeric: tabular-nums;",
    click: () => { setCount((value) => value + 1) },
  }, () => `Count: ${count()}`)
})
