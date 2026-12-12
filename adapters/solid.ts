import { createRenderer } from "@solidjs/universal"
import { flush } from "solid-js"
import { createHost, type Handle } from "../host/index.ts"

const host = createHost()

type Attr = string | null | undefined
type Events = Pick<Handle, "click" | "input" | "scroll">
type Props = Events & Record<string, Attr | (() => Attr) | Events[keyof Events]>
type Child = Handle | string | number | boolean | null | undefined | readonly Child[]

// Solid can remove and reinsert the same handle during keyed reconciliation.
// Hide pending removals from its traversal without destroying the Blitz nodes.
const removed = new Set<Handle>()

function nextLive(node: Handle | undefined) {
  while (node && removed.has(node)) node = node.next
  return node
}

function isEvent(name: string): name is keyof Events {
  return name === "click" || name === "input" || name === "scroll"
}

function setEvent<K extends keyof Events>(node: Events, name: K, handler: Events[K]) {
  node[name] = handler
}

const renderer = createRenderer<Handle>({
  createElement: host.element,
  createTextNode: host.text,
  createSentinel: host.marker,
  isTextNode: (node) => node.id >= 0 && node.tag === undefined,
  replaceText: host.setText,
  insertNode(parent, node, before) {
    removed.delete(node)
    host.insert(parent, node, before)
  },
  removeNode(_parent, node) {
    removed.add(node)
  },
  setProperty(node, name, value) {
    if (isEvent(name)) setEvent(node, name, value as Events[keyof Events])
    else host.attr(node, name, value as Attr)
  },
  getParentNode: (node) => removed.has(node) ? undefined : node.parent,
  getFirstChild: (node) => nextLive(node.first),
  getNextSibling: (node) => nextLive(node.next),
})

// Omit the anchor to manage all children; use null for a region after existing children.
export function insert(parent: Handle, children: () => Child, before?: Handle | null): void {
  renderer.insert(parent, children, before)
}

function appendStatic(parent: Handle, child: Child): void {
  if (child == null || typeof child === "boolean") return
  if (typeof child === "string" || typeof child === "number") {
    if (child !== "") renderer.insertNode(parent, renderer.createTextNode(String(child)))
  } else if ("id" in child) {
    renderer.insertNode(parent, child)
  } else {
    for (const item of child) appendStatic(parent, item)
  }
}

export function h(tag: string, props?: Props | null, children?: Child | (() => Child)): Handle {
  const node = renderer.createElement(tag)
  if (props) {
    for (const name in props) {
      const value = props[name]
      if (!isEvent(name) && typeof value === "function") {
        renderer.effect(value as () => Attr, (current) => host.attr(node, name, current))
      } else {
        renderer.setProp(node, name, value)
      }
    }
  }
  if (typeof children === "function") insert(node, children)
  else appendStatic(node, children)
  return node
}

export function start(view: () => Handle): void {
  let stop: (() => void) | undefined
  host.start({
    mount() {
      stop = renderer.render(view, host.root)
    },
    dispose() {
      stop?.()
      stop = undefined
    },
    run(action) {
      try {
        flush(action)
      } finally {
        removals: for (const node of removed) {
          if (!node.parent) continue
          for (let parent: Handle | undefined = node.parent; parent; parent = parent.parent) {
            if (removed.has(parent)) continue removals
          }
          host.remove(node)
        }
        removed.clear()
      }
      host.commit()
    },
  })
}
