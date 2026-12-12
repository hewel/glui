import { expect, test } from "bun:test"
import { exports as paths } from "@ui-sdk/core/package.json"
import { createHost } from "../host/index.ts"
import { catalog } from "../examples/gallery/catalog.ts"
import { ui } from "./ui-sdk.ts"

test("the catalog covers all shipped component entries and the two shared-entry pages exactly once", () => {
  const components = Object.entries(paths).filter(([, entry]) => entry.default?.startsWith("./dist/components/"))
    .map(([path]) => path.slice(2))
  // Preferences is in core itself; Textarea shares the Input module.
  expect(catalog.map(({ slug }) => slug).sort()).toEqual([...components, "preferences", "textarea"].sort())
})

test("keyboard navigation follows moved siblings, skips disabled choices and respects a rejected controlled change", () => {
  const host = createHost()
  const items = []
  const selected = []
  let group, reorder, allow = false
  host.start({
    extension: ui,
    mount() {
      group = host.element("div")
      for (const value of ["one", "two", "three", "four"]) {
        const item = host.element("button")
        host.attr(item, "ui:slot", "item")
        host.attr(item, "ui:value", value)
        if (value === "two") host.attr(item, "ui:disabled", "true")
        host.listen(item, "click", () => {
          selected.push(value)
          if (allow) host.attr(group, "ui:value", value)
          host.commit()
        })
        host.insert(group, item)
        items.push(item)
      }
      host.attr(group, "ui:root", "segmented-control")
      host.attr(group, "ui:value", "one")
      host.insert(host.root, group)
      reorder = host.element("button")
      host.listen(reorder, "click", () => {
        host.insert(group, items[3], items[2])
        host.commit()
      })
      host.insert(host.root, reorder)
      host.commit()
    },
    dispose() { host.clear(host.root); host.commit() },
  })
  globalThis.blitzTurn("mount", 0)
  const right = () => globalThis.blitzTurn("keydown", items[0].id, { key: "ArrowRight" }, true)
  const rejected = right()
  expect(selected).toEqual(["three"])
  expect(rejected.some(([op, , name]) => op === "attr" && name === "aria-checked")).toBe(false)
  allow = true
  globalThis.blitzTurn("click", reorder.id)
  const accepted = right()
  expect(selected).toEqual(["three", "four"])
  expect(accepted).toContainEqual(["attr", items[3].id, "aria-checked", "true"])
  expect(accepted).toContainEqual(["attr", items[0].id, "aria-checked", "false"])
  expect(accepted).toContainEqual(["focus", items[3].id])
  globalThis.blitzTurn("dispose", 0)
})
