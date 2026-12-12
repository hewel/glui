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
      button.click = () => {
        const words = []
        host.schedule(() => {
          words.push("one")
          host.schedule(() => {
            host.setText(label, words.join(" "))
            host.commit()
          })
        })
        host.schedule(() => words.push("two"))
      }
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
