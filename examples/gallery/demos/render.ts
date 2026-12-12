import { isEvent, type EventMap, type EventName, type Handle, type HostExtension } from "../../../host/index.ts"
import { deliver, type Notify } from "../../../host/events.ts"
import type { Child, Props, View } from "./view.ts"

// The frontend owns the mount point. Only this subtree uses the small, synchronous
// example views. Keep edited controls and captured pointers alive across updates.
export function renderer(host: Parameters<HostExtension>[0], attr: ReturnType<HostExtension>["attr"]) {
  const { tree } = host
  const rendered = new WeakMap<Handle, View | string>()
  const ids = new Map<string, Handle>()
  let dirty = true
  let space: Handle | undefined

  const notify: Notify = (node, ...event) => {
    const view = rendered.get(node)
    if (!view || typeof view === "string") return host.notify(node, ...event)
    const result = deliver(node, ...event)
    if (result !== false) dirty = true
    return result
  }

  function keys(node: Handle, props: Props) {
    // Core handles its own presses. Plain Blitz buttons also need keyboard activation.
    if (node.tag !== "button" || props["ui:root"] || props["ui:slot"] || !props.click) return
    host.listen(node, "keydown", (event) => {
      const { key, isComposing, altKey, ctrlKey, metaKey, repeat } = event
      if (props.keydown) {
        const result = props.keydown(event)
        if (result?.handled !== false) return result
      }
      if (isComposing || altKey || ctrlKey || metaKey || (key !== "Enter" && key !== " ")) return { handled: false }
      if (!repeat && !props.disabled && props["aria-disabled"] !== "true") {
        if (key === "Enter") props.click!(undefined)
        else space = node
      }
      return { preventDefault: true }
    }, { synchronous: true })
    host.listen(node, "keyup", (event) => {
      if (event.key !== " " || space !== node) return props.keyup?.(event)
      space = undefined
      if (!event.isComposing && !props.disabled && props["aria-disabled"] !== "true") props.click!(undefined)
      return { preventDefault: true }
    }, { synchronous: true })
    host.listen(node, "blur", (event) => {
      if (space === node) space = undefined
      return props.blur?.(event)
    })
  }

  function property(node: Handle, name: string, value: Props[string]) {
    if (isEvent(name)) {
      const synchronous = name === "keydown" || name === "keyup" || name === "pointerdown"
      host.listen(node, name, value as ((event: EventMap[EventName]) => void) | undefined, { synchronous })
    } else if (name === "checked" || (name === "value" && (node.tag === "input" || node.tag === "textarea"))) {
      tree.setProp(node, name, value)
    } else {
      if (name === "id" && typeof value === "string") ids.set(value, node)
      attr(node, name, value == null || value === false ? null : value === true ? "" : String(value))
    }
  }

  function patch(parent: Handle, children: Child[]) {
    let node = parent.first
    for (const child of children) {
      if (child == null || child === false) continue
      if (node && child === rendered.get(node)) {
        node = node.next
        continue
      }
      if (typeof child === "string") {
        if (!node || node.tag) {
          const text = tree.text(child)
          rendered.set(text, child)
          tree.insert(parent, text, node)
        } else {
          if (rendered.get(node) !== child) tree.setText(node, child)
          rendered.set(node, child)
          node = node.next
        }
        continue
      }
      const { tag, props } = child
      let current = node
      const key = props.id
      if (typeof key === "string") {
        const keyed = ids.get(key)
        current = keyed?.parent === parent ? keyed : undefined
      } else if (current?.tag && (rendered.get(current) as View).props.id) current = undefined
      if (!current || current.tag !== tag) current = tree.element(tag)
      const previous = rendered.get(current) as View | undefined
      if (previous) {
        for (const name in previous.props) if (!(name in props)) property(current, name, undefined)
      }
      for (const name in props) {
        if (props[name] !== previous?.props[name]) property(current, name, props[name])
      }
      keys(current, props)
      rendered.set(current, child)
      patch(current, child.children)
      if (current !== node) tree.insert(parent, current, node)
      else node = node.next
    }
    while (node) {
      const next = node.next
      tree.remove(node)
      node = next
    }
  }

  return {
    notify,
    update(root: Handle, view: () => View) {
      if (!dirty) return
      dirty = false
      patch(root, [view()])
      for (const [id, node] of ids) if (!host.alive(node)) ids.delete(id)
      if (space && !host.alive(space)) space = undefined
    },
    ids,
  }
}
