import { encoder } from "../encoder.ts"
import type { Listeners } from "./events.ts"

export type Handle = {
  readonly id: number
  readonly tag?: string
  listeners?: Listeners
  mask?: number
  extensionMask?: number
  value?: string
  checked?: boolean
  commands?: Record<string, string | undefined>
  parent?: Handle
  first?: Handle
  last?: Handle
  next?: Handle
  previous?: Handle
}

// A move must not scan all siblings in a large keyed table.
function detach(node: Handle) {
  const { parent, previous, next } = node
  if (parent === undefined) return
  if (previous === undefined) parent.first = next
  else previous.next = next
  if (next === undefined) parent.last = previous
  else next.previous = previous
  node.parent = node.previous = node.next = undefined
}

export function createTree() {
  const ops = encoder()
  const root: Handle = { id: 0 }
  const nodes = new Map<number, Handle>()
  let nextId = 1

  function allocate(tag?: string): Handle {
    if (nextId > 0xffffffff) throw new Error("Logical node IDs exhausted")
    const node = { id: nextId++, tag }
    nodes.set(node.id, node)
    return node
  }

  function forget(node: Handle) {
    nodes.delete(node.id)
    for (let child = node.first; child !== undefined; child = child.next) forget(child)
  }

  function remove(node: Handle) {
    detach(node)
    if (node.id < 0) return
    forget(node)
    ops.remove(node.id)
  }

  function setProp(node: Handle, name: string, value: unknown) {
    if (name === "value") {
      if (value != null && typeof value !== "string") throw TypeError("value requires a string")
      if (node.value === (value ?? undefined)) return
      node.value = value ?? undefined
    } else if (name === "checked") {
      if (value != null && typeof value !== "boolean") throw TypeError("checked requires a boolean")
      if (node.checked === (value ?? undefined)) return
      node.checked = value ?? undefined
    } else {
      throw Error(`Unsupported native property: ${name}`)
    }
    ops.prop(node.id, name, value == null ? null : String(value))
  }

  function scrollTo(node: Handle, x: number, y: number) {
    if (![x, y].every(v => Number.isInteger(v) && v >= 0 && v <= 0xffffffff)) {
      throw RangeError("scrollTo expects unsigned CSS pixel offsets")
    }
    ops.scrollTo(node.id, x, y)
  }

  function attr(node: Handle, name: string, value?: string | null) {
    // Renderer-friendly one-shot commands. A redraw with the same token must
    // never steal focus or fight the user's scrolling.
    if (name === "blitz:scroll-reset" || name === "blitz:focus" || name === "blitz:scroll-into-view") {
      const tokens = node.commands ??= {}
      if (tokens[name] === (value ?? undefined)) return
      tokens[name] = value ?? undefined
      if (value != null) {
        if (name === "blitz:scroll-reset") scrollTo(node, 0, 0)
        else if (name === "blitz:focus") ops.focus(node.id)
        else ops.scrollIntoView(node.id)
      }
      return
    }
    ops.attr(node.id, name, value ?? null)
  }

  return {
    root, nodes, ops, attr, setProp, scrollTo,
    removeProp(node: Handle, name: string) { setProp(node, name, undefined) },
    focus(node: Handle) { ops.focus(node.id) },
    scrollIntoView(node: Handle) { ops.scrollIntoView(node.id) },
    // Framework comment anchors participate in sibling order but are not Blitz nodes.
    marker(): Handle { return { id: -1 } },
    element(tag: string) {
      const node = allocate(tag)
      ops.el(node.id, tag)
      return node
    },
    text(value: string) {
      const node = allocate()
      ops.text(node.id, value)
      return node
    },
    setText(node: Handle, value: string) { ops.setText(node.id, value) },
    insert(parent: Handle, node: Handle, anchor?: Handle | null) {
      let before = anchor ?? undefined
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
      if (node.id < 0) return
      while (before !== undefined && before.id < 0) before = before.next
      ops.insert(parent.id, node.id, before?.id ?? null)
    },
    remove,
    clear(parent: Handle) {
      while (parent.first) remove(parent.first)
    }
  }
}
