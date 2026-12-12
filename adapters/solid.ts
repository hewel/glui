import { createRenderer } from "@solidjs/universal"
import { flush } from "solid-js"
import { createHost, isEvent, type EventMap, type EventName, type EventResult, type Handle, type HostExtension } from "../host/index.ts"

const host = createHost()

type Attr = string | null | undefined
type Binding<T> = T | (() => T)
type Handler<K extends EventName> = (payload: EventMap[K]) => void | EventResult
type EventBinding<K extends EventName> = Handler<K> | {
  readonly handler: Handler<K>
  readonly preventDefault?: boolean | "always"
  readonly capturePointer?: boolean
  readonly synchronous?: boolean
}
type Events = { readonly [K in EventName]?: EventBinding<K> }
type Props = Events & {
  readonly value?: Binding<Attr>
  readonly checked?: Binding<boolean | null | undefined>
  readonly [name: string]: Binding<Attr> | Binding<boolean | null | undefined> | Events[EventName]
}
type Child = Handle | string | number | boolean | null | undefined | readonly Child[] | (() => Child)

// Solid can remove and reinsert the same handle during keyed reconciliation.
// Hide pending removals from its traversal without destroying the Blitz nodes.
const removed = new Set<Handle>()

function nextLive(node: Handle | undefined) {
  while (node && removed.has(node)) node = node.next
  return node
}

function bindEvent<K extends EventName>(node: Handle, name: K, props: Events) {
  const binding = props[name]
  if (typeof binding === "function") host.listen(node, name, binding)
  else if (binding) host.listen(node, name, binding.handler, binding)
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
    if (name === "value" || name === "checked") host.setProp(node, name, value)
    else host.attr(node, name.startsWith("attr:") ? name.slice(5) : name,
      typeof value === "boolean" ? value ? "" : null : value as Attr)
  },
  getParentNode: (node) => removed.has(node) ? undefined : node.parent,
  getFirstChild: (node) => nextLive(node.first),
  getNextSibling: (node) => nextLive(node.next),
})

// Omit the anchor to manage all children; use null for a region after existing children.
export function insert(parent: Handle, children: () => Child, before?: Handle | null): void {
  renderer.insert(parent, children, before)
}

function append(parent: Handle, child: Child): void {
  if (child == null || typeof child === "boolean") return
  if (typeof child === "string" || typeof child === "number") {
    if (child !== "") renderer.insertNode(parent, renderer.createTextNode(String(child)))
  } else if (typeof child === "function") {
    // Give each accessor its own region even when its neighbors also change.
    const end = host.marker()
    renderer.insertNode(parent, end)
    insert(parent, child, end)
  } else if ("id" in child) {
    renderer.insertNode(parent, child)
  } else {
    for (const item of child) append(parent, item)
  }
}

export function h(tag: string, props?: Props | null, children?: Child): Handle {
  const node = renderer.createElement(tag)
  if (props) {
    for (const name in props) {
      if (isEvent(name)) {
        bindEvent(node, name, props)
        continue
      }
      const value = props[name]
      if (typeof value === "function") {
        renderer.effect(value as () => Attr | boolean, (current) => {
          renderer.setProp(node, name, current)
        })
      } else {
        renderer.setProp(node, name, value)
      }
    }
  }
  if (typeof children === "function") insert(node, children)
  else append(node, children)
  return node
}

export function start(view: () => Handle, extension?: HostExtension): void {
  let stop: (() => void) | undefined
  host.start({
    extension,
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
