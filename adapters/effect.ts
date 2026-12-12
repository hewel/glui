import * as Effect from "effect/Effect"
import * as Exit from "effect/Exit"
import * as Scope from "effect/Scope"
import * as Renderer from "../../../ui/packages/ui/src/Renderer.ts"
import type * as View from "../../../ui/packages/ui/src/View.ts"
import { CurrentExecutor } from "../../../ui/packages/ui/src/internal/executor.ts"
import { createHost, type Handle } from "../host/index.ts"

export const blitz: View.Vocabulary<View.Elements & { readonly Host: never }> = {
  name: "blitz",
  tags: {}
}

type Element = Handle & {
  handlers?: Renderer.Events["handlers"]
  dispatch?: Renderer.Dispatch
}

type Mount = (container: unknown) => Effect.Effect<unknown, never, Renderer.Renderer | Scope.Scope>

/** Mount an Effect UI root in a scope that closes when the native tree is disposed. */
export function start(mount: Mount, vocabulary = blitz) {
  const native = createHost()
  const executor = { scheduler: undefined, schedule: native.schedule }
  let scope: Scope.Closeable
  const host: Renderer.Host<Element> = {
    elements: [vocabulary.name],
    controlled: new Set(),
    runsMounts: false,
    createElement: native.element,
    createText: native.text,
    setText: native.setText,
    setAttr: native.attr,
    setProp(_node, name) {
      throw Error(`Blitz does not support the property ${name}; use attributes instead`)
    },
    insertBefore: native.insert,
    remove: native.remove,
    parentOf: (node) => node.parent,
    nextOf: (node) => node.next,
    setEvents(node, handlers, dispatch) {
      node.handlers = handlers
      node.dispatch = dispatch
    },
    commit: native.commit
  }

  native.start({
    mount() {
      scope = Scope.makeUnsafe()
      Effect.runSync(mount(native.root).pipe(
        Scope.provide(scope),
        Effect.provide(Renderer.layer(host)),
        Effect.provideService(CurrentExecutor, executor)
      ))
    },
    notify(node: Element, type, payload) {
      const handler = node.handlers?.[type]
      if (handler === undefined) return false
      node.dispatch!(type, handler, payload)
      return true
    },
    dispose() { Effect.runSync(Scope.close(scope, Exit.void)) }
  })
}
