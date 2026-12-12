import * as Effect from "effect/Effect"
import * as Exit from "effect/Exit"
import * as Schema from "effect/Schema"
import * as Scope from "effect/Scope"
import * as Component from "../../ui/packages/ui/src/Component.ts"
import * as Renderer from "../../ui/packages/ui/src/Renderer.ts"
import type * as View from "../../ui/packages/ui/src/View.ts"
import { CurrentExecutor } from "../../ui/packages/ui/src/internal/executor.ts"

type Op =
  | ["el", id: number, tag: string]
  | ["text" | "setText", id: number, text: string]
  | ["attr", id: number, name: string, value: string | null]
  | ["insert", parent: number, id: number, before: number | null]
  | ["remove", id: number]

type Request = { type: "mount" } | { type: "click"; id: number } | { type: "dispose" }

type Handle = {
  readonly id: number
  readonly children?: Handle[]
  parent?: Handle
  click?: () => void
}

const blitz: View.Vocabulary<View.Elements & { readonly Host: never }> = {
  name: "blitz",
  tags: {}
}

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

const root: Handle = { id: 0, children: [] }
const nodes = new Map<number, Handle>()
let nextId = 1
let scope: Scope.Closeable | undefined
const ops: Op[] = []
let committed = 0

const detach = (node: Handle) => {
  const siblings = node.parent?.children
  if (siblings !== undefined) {
    siblings.splice(siblings.indexOf(node), 1)
    node.parent = undefined
  }
}

const forget = (node: Handle) => {
  nodes.delete(node.id)
  if (node.children !== undefined) {
    for (const child of node.children) forget(child)
  }
}

const host: Renderer.Host<Handle> = {
  elements: [blitz.name],
  controlled: new Set(),
  runsMounts: false,
  createElement(tag) {
    const node: Handle = { id: nextId++, children: [] }
    nodes.set(node.id, node)
    ops.push(["el", node.id, tag])
    return node
  },
  createText(text) {
    const node: Handle = { id: nextId++ }
    nodes.set(node.id, node)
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
    throw new Error(`The Blitz prototype does not support the property ${name}`)
  },
  insertBefore(parent, node, before) {
    if (node === before) return
    const children = parent.children!
    detach(node)
    if (before === undefined) children.push(node)
    else children.splice(children.indexOf(before), 0, node)
    node.parent = parent
    ops.push(["insert", parent.id, node.id, before?.id ?? null])
  },
  remove(node) {
    detach(node)
    forget(node)
    ops.push(["remove", node.id])
  },
  parentOf: (node) => node.parent,
  nextOf(node) {
    const siblings = node.parent?.children
    return siblings?.[siblings.indexOf(node) + 1]
  },
  setEvents(node, handlers, dispatch) {
    const click = handlers.click
    node.click = click === undefined ? undefined : () => dispatch("click", click, undefined)
  },
  commit() {
    committed = ops.length
  }
}

// Effect UI normally queues rendering as a microtask. An Ibex bridge turn
// drains that same render work before returning its committed native batch.
const tasks: Array<() => void> = []
const executor = { scheduler: undefined, schedule: (task: () => void) => { tasks.push(task) } }

function prototypeTurn(requestJson: string): string {
  const request: Request = JSON.parse(requestJson)
  switch (request.type) {
    case "mount": {
      if (scope !== undefined) throw new Error("The counter is already mounted")
      const owner = Scope.makeUnsafe()
      Effect.runSync(Renderer.mount(Counter, {}, root).pipe(
        Scope.provide(owner),
        Effect.provide(Renderer.layer(host)),
        Effect.provideService(CurrentExecutor, executor)
      ))
      scope = owner
      break
    }
    case "click": {
      for (let node = nodes.get(request.id); node !== undefined; node = node.parent) {
        if (node.click === undefined) continue
        node.click()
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
      throw new Error("Unknown prototype turn")
  }
  for (let i = 0; i < tasks.length; i++) tasks[i]!()
  tasks.length = 0
  if (committed !== ops.length) throw new Error("Effect UI left an uncommitted native operation")
  const result = JSON.stringify(ops)
  ops.length = 0
  committed = 0
  return result
}

// The embedded VM evaluates a script and looks up the bridge on its global.
declare global {
  var prototypeTurn: (requestJson: string) => string
}
globalThis.prototypeTurn = prototypeTurn
