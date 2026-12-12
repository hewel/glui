import { expect, test } from "bun:test"
import { runInNewContext } from "node:vm"
import { buildStyles } from "./build.mjs"

const { plain, compact, classes } = await buildStyles()

function mount(source) {
  const realm = {}
  runInNewContext(source, realm)
  const snapshot = Array.from(realm.blitzTurn("mount", 0), (op) => [...op])
  const ids = new Map(snapshot.filter(([kind, , name]) => kind === "attr" && name === "id")
    .map(([, id, , name]) => [name, id]))
  return {
    snapshot,
    ids,
    click: (name) => Array.from(realm.blitzTurn("click", ids.get(name)), (op) => [...op]),
    dispose: () => Array.from(realm.blitzTurn("dispose", 0), (op) => [...op])
  }
}

function expandStyles(ops) {
  return ops.map((op) => {
    if (op[0] !== "styleId") return op
    const className = classes[op[2]]
    if (className === undefined) throw new Error(`Unregistered style ID ${op[2]}`)
    return ["attr", op[1], "class", className]
  })
}

test("the compact Disclosure replays the same turns as the plain Disclosure", () => {
  const baseline = mount(plain)
  const candidate = mount(compact)
  expect(expandStyles(candidate.snapshot)).toEqual(baseline.snapshot)
  const rowIds = new Set(Array.from({ length: 16 }, (_, i) => candidate.ids.get(`style-row-${i}`)))
  const rows = candidate.snapshot.filter(([kind, id]) => kind === "styleId" && rowIds.has(id))
  expect(rows.map(([, id]) => id)).toEqual([...rowIds])
  expect(new Set(rows.map(([, , style]) => style))).toEqual(new Set([rows[0][2]]))

  for (const action of [
    "trigger", "theme", "padding", "grow", "width", "class", "unset", "class", "width", "trigger"
  ]) {
    expect(expandStyles(candidate.click(`style-${action}`))).toEqual(baseline.click(`style-${action}`))
  }
  expect(expandStyles(candidate.dispose())).toEqual(baseline.dispose())
})

test("only the changed variable or final Class crosses the bridge", () => {
  const ui = mount(compact)
  const id = ui.ids.get("style-probe")
  const panel = ui.ids.get("style-panel")
  const trigger = ui.ids.get("style-trigger")
  const probe = ui.snapshot.filter(([, target]) => target === id)
  const [, , variable, initial] = probe.find(([op]) => op === "var")
  expect(initial).toBe("224px")
  const [, , , initialClass] = probe.find(([op, , attr]) => op === "attr" && attr === "class")

  const opened = ui.click("style-trigger")
  expect(opened).toContainEqual(["attr", panel, "hidden", null])
  expect(opened).toContainEqual(["attr", trigger, "aria-expanded", "true"])
  expect(ui.click("style-theme")).toContainEqual(["attr", ui.ids.get("style-root"), "data-theme", "dark"])

  const probeOps = (ops) => ops.filter(([, target]) => target === id)
  expect(probeOps(ui.click("style-grow"))).toEqual([["var", id, variable, "240px"]])
  const padded = probeOps(ui.click("style-padding"))
  expect(padded).toEqual([["attr", id, "class", expect.any(String)]])
  const originalTokens = new Set(initialClass.split(" "))
  const local = padded[0][3].split(" ").filter((name) => !originalTokens.has(name))

  const fixed = probeOps(ui.click("style-width"))
  expect(fixed).toContainEqual(["var", id, variable, null])
  const [, , , fixedClass] = fixed.find(([kind, , name]) => kind === "attr" && name === "class")
  expect(probeOps(ui.click("style-class"))).toEqual([["attr", id, "class", `${fixedClass} fixture-emphasis`]])
  const unset = probeOps(ui.click("style-unset"))
  expect(unset).toEqual([["attr", id, "class", expect.any(String)]])
  const localTokens = new Set(local)
  expect(unset[0][3]).toBe([...fixedClass.split(" ").filter((name) => !localTokens.has(name)), "fixture-emphasis"].join(" "))
  expect(probeOps(ui.click("style-width"))).toContainEqual(["var", id, variable, "240px"])
  expect(ui.click("style-trigger")).toContainEqual(["attr", panel, "hidden", ""])
  ui.dispose()
})
