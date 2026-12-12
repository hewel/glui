import { expect, test } from "bun:test"
import * as Effect from "effect/Effect"
import * as Renderer from "../../ui/packages/ui/src/Renderer.ts"
import { CurrentExecutor } from "../../ui/packages/ui/src/internal/executor.ts"
import { start } from "./adapters/effect.ts"
import { createHost } from "./host/index.ts"

test("a descendant notification settles nested tasks in order before publishing the parent update", () => {
  const host = createHost()
  let label
  host.start({
    mount() {
      const button = host.element("button")
      label = host.text("initial")
      host.insert(button, label)
      host.insert(host.root, button)
      host.listen(button, "click", () => {
        const words = []
        host.schedule(() => {
          words.push("one")
          host.schedule(() => {
            host.setText(label, words.join(" "))
            host.commit()
          })
        })
        host.schedule(() => words.push("two"))
      })
      host.commit()
    },
    dispose() {
      host.clear(host.root)
      host.commit()
    }
  })
  globalThis.blitzTurn("mount", 0)
  expect(globalThis.blitzTurn("click", label.id)).toEqual([["setText", label.id, "one two"]])
  globalThis.blitzTurn("dispose", 0)
  expect(globalThis.blitzTurn("click", label.id)).toEqual([])
})

test("cancellation follows handled results and capture goes to the listening ancestor", () => {
  const host = createHost()
  let child, parent
  host.start({
    mount() {
      parent = host.element("div")
      child = host.element("button")
      host.insert(parent, child)
      host.insert(host.root, parent)
      host.listen(parent, "pointerdown", () => {}, { capturePointer: true, preventDefault: true })
      host.listen(child, "keydown", ({ key }) => ({ handled: key === "Escape" }), { preventDefault: true })
      host.listen(child, "keyup", () => ({ handled: false }), { preventDefault: "always" })
      host.commit()
    },
    dispose() { host.clear(host.root); host.commit() }
  })
  globalThis.blitzTurn("mount", 0)
  expect(globalThis.blitzTurn("pointerdown", child.id, {}, true)).toEqual([["decide", parent.id, 3]])
  expect(globalThis.blitzTurn("keydown", child.id, { key: "Tab" }, true)).toEqual([])
  expect(globalThis.blitzTurn("keydown", child.id, { key: "Escape" }, true)).toEqual([["decide", child.id, 1]])
  expect(globalThis.blitzTurn("keyup", child.id, {}, true)).toEqual([["decide", child.id, 1]])
  globalThis.blitzTurn("dispose", 0)
})

test("focusin reports movement within a group; element scroll and focus do not bubble", () => {
  const host = createHost()
  const events = []
  let one, two
  host.start({
    mount() {
      const group = host.element("div")
      one = host.element("input")
      two = host.element("input")
      host.insert(group, one)
      host.insert(group, two)
      host.insert(host.root, group)
      host.listen(group, "scroll", () => events.push("scroll"))
      host.listen(group, "focus", () => events.push("focus"))
      host.listen(group, "focusin", ({ relatedTargetInside }) => events.push(relatedTargetInside))
      host.commit()
    },
    dispose() { host.clear(host.root); host.commit() }
  })
  globalThis.blitzTurn("mount", 0)
  globalThis.blitzTurn("focus", one.id, null)
  globalThis.blitzTurn("focusin", one.id, null)
  globalThis.blitzTurn("scroll", one.id, { top: 10 })
  globalThis.blitzTurn("focusin", two.id, one.id)
  expect(events).toEqual([false, true])
  globalThis.blitzTurn("dispose", 0)
})

test("a nested render task cannot publish a prefix with an uncommitted tail", () => {
  start((root) => Effect.gen(function*() {
    const { host } = yield* Renderer.Renderer
    const executor = yield* CurrentExecutor
    const node = host.createText("first")
    host.insertBefore(root, node, undefined)
    host.commit()
    executor.schedule(() => executor.schedule(() => host.setText(node, "late")))
  }))
  expect(() => globalThis.blitzTurn("mount", 0)).toThrow("Uncommitted native operation")
})
