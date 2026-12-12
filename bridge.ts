import * as Effect from "effect/Effect"
import * as Exit from "effect/Exit"
import * as Scope from "effect/Scope"
import * as Renderer from "../../ui/packages/ui/src/Renderer.ts"
import type * as View from "../../ui/packages/ui/src/View.ts"
import { CurrentExecutor } from "../../ui/packages/ui/src/internal/executor.ts"

export const blitz: View.Vocabulary<View.Elements & { readonly Host: never }> = {
  name: "blitz",
  tags: {}
}

type Op =
  | ["el", id: number, tag: string]
  | ["text" | "setText", id: number, text: string]
  | ["attr", id: number, name: string, value: string | null]
  | ["insert", parent: number, id: number, before: number | null]
  | ["remove", id: number]

type Handle = {
  readonly id: number
  parent?: Handle
  first?: Handle
  last?: Handle
  next?: Handle
  previous?: Handle
  handlers?: Renderer.Events["handlers"]
  dispatch?: Renderer.Dispatch
}

type Mount = (container: unknown) => Effect.Effect<unknown, never, Renderer.Renderer | Scope.Scope>

// Keyed moves and nextOf must not scan all the siblings of each row.
function detach(node: Handle) {
  const { parent, previous, next } = node
  if (parent === undefined) return
  if (previous === undefined) parent.first = next
  else previous.next = next
  if (next === undefined) parent.last = previous
  else next.previous = previous
  node.parent = node.previous = node.next = undefined
}

/** Register one synchronous Effect UI tree per Ibex realm. Events are notifications after native default actions. */
export function start(mount: Mount, vocabulary = blitz) {
  const root: Handle = { id: 0 }
  const nodes = new Map<number, Handle>()
  const ops: Op[] = []
  const tasks: Array<() => void> = []
  const executor = { scheduler: undefined, schedule: (task: () => void) => { tasks.push(task) } }
  let nextId = 1
  let scope: Scope.Closeable | undefined
  let committed = 0

  function allocate(): Handle {
    if (nextId > 0xffffffff) throw new Error("Logical node IDs exhausted")
    const node = { id: nextId++ }
    nodes.set(node.id, node)
    return node
  }

  function forget(node: Handle) {
    nodes.delete(node.id)
    for (let child = node.first; child !== undefined; child = child.next) forget(child)
  }

  const host: Renderer.Host<Handle> = {
    elements: [vocabulary.name],
    controlled: new Set(),
    runsMounts: false,
    createElement(tag) {
      const node = allocate()
      ops.push(["el", node.id, tag])
      return node
    },
    createText(text) {
      const node = allocate()
      ops.push(["text", node.id, text])
      return node
    },
    setText(node, text) {
      ops.push(["setText", node.id, text])
    },
    setAttr(node, name, value) {
      ops.push(["attr", node.id, name, value ?? null])
    },
    setProp(_node, name) {
      throw new Error(`Blitz does not support the property ${name}; use attributes instead`)
    },
    insertBefore(parent, node, before) {
      if (node === before || (node.parent === parent && node.next === before)) return
      detach(node)
      const previous = before === undefined ? parent.last : before.previous
      node.parent = parent
      node.next = before
      node.previous = previous
      if (previous === undefined) parent.first = node
      else previous.next = node
      if (before === undefined) parent.last = node
      else before.previous = node
      ops.push(["insert", parent.id, node.id, before?.id ?? null])
    },
    remove(node) {
      detach(node)
      forget(node)
      ops.push(["remove", node.id])
    },
    parentOf: (node) => node.parent,
    nextOf: (node) => node.next,
    setEvents(node, handlers, dispatch) {
      node.handlers = handlers
      node.dispatch = dispatch
    },
    commit() {
      committed = ops.length
    }
  }

  globalThis.blitzTurn = (type, id, value, height) => {
    // The native caller consumes the returned array synchronously, before the next call.
    ops.length = committed = 0
    switch (type) {
      case "mount": {
        if (scope !== undefined) throw new Error("Already mounted")
        scope = Scope.makeUnsafe()
        Effect.runSync(mount(root).pipe(
          Scope.provide(scope),
          Effect.provide(Renderer.layer(host)),
          Effect.provideService(CurrentExecutor, executor)
        ))
        break
      }
      case "click":
      case "input":
      case "scroll": {
        for (let node = nodes.get(id); node !== undefined; node = node.parent) {
          const handler = node.handlers?.[type]
          if (handler === undefined) continue
          node.dispatch!(type, handler, type === "scroll" ? { top: value, height } : value)
          break
        }
        break
      }
      case "dispose": {
        if (scope !== undefined) {
          Effect.runSync(Scope.close(scope, Exit.void))
          scope = undefined
        }
        break
      }
      default:
        throw new Error("Unknown host event")
    }
    // A render task can enqueue another task. Publish only after the final commit.
    for (let i = 0; i < tasks.length; i++) tasks[i]!()
    tasks.length = 0
    if (committed !== ops.length) throw new Error("Uncommitted native operation")
    return ops
  }
}

declare global {
  var blitzTurn: (
    type: "mount" | "click" | "input" | "scroll" | "dispose",
    id: number,
    value?: string | number,
    height?: number
  ) => Op[]
}
