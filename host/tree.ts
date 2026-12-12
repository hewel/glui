import { encoder } from "../encoder.ts"

export type Handle = {
  readonly id: number
  readonly tag?: string
  click?: () => void
  input?: (value: string) => void
  scroll?: (viewport: { top: number; height: number }) => void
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

  return {
    root, nodes, ops,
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
    attr(node: Handle, name: string, value?: string | null) { ops.attr(node.id, name, value ?? null) },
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
