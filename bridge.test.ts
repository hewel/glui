import { expect, test } from "bun:test"
import * as Effect from "effect/Effect"
import * as Renderer from "../../ui/packages/ui/src/Renderer.ts"
import { CurrentExecutor } from "../../ui/packages/ui/src/internal/executor.ts"
import { start } from "./bridge.ts"

test("a nested render task cannot publish a prefix with an uncommitted tail", () => {
  start((root) => Effect.gen(function*() {
    const { host } = yield* Renderer.Renderer
    const executor = yield* CurrentExecutor
    const node = host.createText("first")
    host.insertBefore(root, node, undefined)
    host.commit!()
    executor.schedule(() => executor.schedule(() => host.setText(node, "late")))
  }))
  expect(() => globalThis.prototypeTurn('{"type":"mount"}')).toThrow("Uncommitted native operation")
})
