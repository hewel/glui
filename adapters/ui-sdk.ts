import type { Attrs, OptionsOf, Part, Primitive, PrimitiveInstance } from "@ui-sdk/core"
import { accordion } from "@ui-sdk/core/accordion"
import { button } from "@ui-sdk/core/button"
import { collapsible } from "@ui-sdk/core/collapsible"
import { meter } from "@ui-sdk/core/meter"
import { separator } from "@ui-sdk/core/separator"
import { progress } from "@ui-sdk/core/progress"
import { segmentedControl } from "@ui-sdk/core/segmented-control"
import { switchPrimitive } from "@ui-sdk/core/switch"
import { tabs } from "@ui-sdk/core/tabs"
import { toggle } from "@ui-sdk/core/toggle"
import { attrs, handlers, present, subscribe } from "@ui-sdk/core/renderer"
import type { EventMap, Handle, HostExtension } from "../host/index.ts"

// The framework owns controlled values and children. A Core change request
// delivers the existing click binding of the part that requested it.
type Inputs = { value?: string; disabled?: string; max?: string }
type Definition = { primitive: Primitive; options: (inputs: Inputs, accept: () => void) => object }

function define<P extends Primitive>(primitive: P,
  options: (inputs: Inputs, accept: () => void) => OptionsOf<P>): Definition {
  return { primitive, options }
}

const definitions = {
  accordion: define(accordion, ({ value }, onValueChange) => ({ value: value ? [value] : [], onValueChange })),
  meter: define(meter, ({ value, max }) => ({ value: Number(value), max: Number(max ?? 100), format: String })),
  separator: define(separator, ({ value }) => ({ orientation: value === "vertical" ? "vertical" : "horizontal" } as const)),
  button: define(button, ({ disabled }, action) => ({ disabled: disabled === "true", action })),
  switch: define(switchPrimitive, ({ value, disabled }, onCheckedChange) => ({
    checked: value === "true", disabled: disabled === "true", onCheckedChange,
  })),
  toggle: define(toggle, ({ value, disabled }, onPressedChange) => ({
    pressed: value === "true", disabled: disabled === "true", onPressedChange,
  })),
  collapsible: define(collapsible, ({ value, disabled }, onOpenChange) => ({
    open: value === "true", disabled: disabled === "true", onOpenChange,
  })),
  progress: define(progress, ({ value, max }) => ({
    value: value === undefined ? null : Number(value), max: max === undefined ? undefined : Number(max), format: String,
  })),
  tabs: define(tabs, ({ value }, onValueChange) => ({ value, onValueChange })),
  "segmented-control": define(segmentedControl, ({ value, disabled }, onValueChange) => ({
    value, disabled: disabled === "true", onValueChange,
  })),
}

type Root = {
  definition: Definition
  instance: PrimitiveInstance
  parts: Set<Binding>
  dirty: boolean
}

type Binding = {
  node: Handle
  root: Root
  part: Part
  events: Partial<Record<keyof HTMLElementEventMap, (event: Event) => void>>
  previous: Attrs
  release: () => void
}

type Entry = Inputs & { root?: string; slot?: string; changed?: boolean; binding?: Binding }
const activation = ["click", "keydown", "keyup", "blur"] as const
const withPointer = [...activation, "pointerdown"] as const

function disabled(binding: Binding) {
  return binding.previous.disabled !== undefined || binding.previous["aria-disabled"] === "true"
}

// Core's DOM roving focus enumerates bound HTMLElements. Walk the committed
// siblings instead; keyed moves can change this order without changing props.
function destination(from: Binding, key: string, entries: Map<Handle, Entry>) {
  const radio = from.part.slot === "item"
  const first = key === "Home", last = key === "End"
  const forward = first || key === "ArrowRight" || (radio && key === "ArrowDown")
  if (!forward && !last && key !== "ArrowLeft" && !(radio && key === "ArrowUp")) return
  const parent = from.node.parent!
  const edge = forward ? parent.first : parent.last
  const step = (node: Handle) => (forward ? node.next : node.previous) ?? edge
  for (let node = first || last ? edge : step(from.node); node; node = step(node)) {
    if (node === from.node) return from
    const candidate = entries.get(node)?.binding
    if (candidate?.root === from.root && candidate.part.slot === from.part.slot && !disabled(candidate)) return candidate
  }
}

function choice(binding: Binding) {
  return binding.part.slot === "tab" || (binding.part.slot === "item" && !!binding.events.click)
}

/** Bind controlled Core primitives without installing a DOM or framework runtime. */
export function createUI(registry: Readonly<Record<string, Definition>>): HostExtension {
  return (host) => {
    const entries = new Map<Handle, Entry>()
    const roots = new Map<Handle, Root>()
    const ids = new WeakMap<Handle, string>()
    let space: Binding | undefined
    let focus: Handle | undefined
    let accepted = false
    const accept = () => { accepted = true }

    function release(binding: Binding, alive: boolean) {
      binding.release()
      binding.root.parts.delete(binding)
      binding.root.dirty = true
      if (space === binding) space = undefined
      if (!alive) return
      host.watch(binding.node, [], [])
      for (const name in binding.previous) {
        if (binding.previous[name] !== undefined) host.attr(binding.node, name, null)
      }
    }

    function bind(node: Handle, entry: Entry, root: Root) {
      const props = entry.root ? undefined : { value: entry.value, disabled: entry.disabled === "true" }
      const part = root.instance.part(entry.slot ?? "root", props)
      const events = handlers(part)
      const binding: Binding = {
        node, root, part, events, previous: {}, release: subscribe(part, () => { root.dirty = true }),
      }
      entry.binding = binding
      root.parts.add(binding)
      root.dirty = true
      if (events.click) {
        const names = events.mousedown ? withPointer : activation
        host.watch(node, names, names)
      }
    }

    function related(binding: Binding, slot: string) {
      for (const other of binding.root.parts) {
        if (other.part.slot === slot && other.part.key === binding.part.key) {
          return ids.get(other.node) ?? attrs(other.part).id
        }
      }
    }

    function render(binding: Binding) {
      const { node, part, previous } = binding
      const next = attrs(part)
      if (ids.has(node)) delete next.id
      if (!present(part)) next.hidden = ""
      // Without DOM refs, Core cannot see which panels are mounted or which
      // generated IDs the author replaced. Link only real, matching parts.
      if (part.slot === "tab" || part.slot === "trigger") next["aria-controls"] = related(binding, "panel")
      if (next.role === "tabpanel") next["aria-labelledby"] = related(binding, "tab")
      if (next.role === "region" && part.slot === "panel") next["aria-labelledby"] = related(binding, "trigger")
      if (next.role === "progressbar" || next.role === "meter") next["aria-labelledby"] = related(binding, "label")
      if (choice(binding)) {
        next.tabindex = next["aria-disabled"] !== "true" &&
          (next["aria-selected"] === "true" || next["aria-checked"] === "true") ? "0" : "-1"
      }
      for (const name in previous) {
        if (!(name in next) && previous[name] !== undefined) host.attr(node, name, null)
      }
      for (const name in next) {
        if (previous[name] !== next[name]) host.attr(node, name, next[name])
      }
      binding.previous = next
    }

    function flush(disposing: boolean) {
      // Renderers disagree about construction order. Resolve roots first and
      // then associate slots with the nearest root, after all moves/removals.
      for (const [node, entry] of entries) {
        const alive = !disposing && host.alive(node)
        const root = roots.get(node)
        if (root && (!alive || !entry.root || registry[entry.root] !== root.definition)) {
          roots.delete(node)
          root.instance.destroy()
        }
        if (!alive || (!entry.root && !entry.slot)) {
          if (entry.binding) release(entry.binding, alive)
          entries.delete(node)
          continue
        }
        if (!entry.root || !entry.changed) continue
        if (!Object.hasOwn(registry, entry.root)) throw Error(`Unknown UI SDK primitive: ${entry.root}`)
        const definition = registry[entry.root]
        const options = { id: `ui-sdk-${node.id}`, ...definition.options(entry, accept) }
        if (root?.definition === definition) root.instance.setOptions(options)
        else roots.set(node, { definition, instance: definition.primitive(options), parts: new Set(), dirty: true })
      }
      for (const [node, entry] of entries) {
        let ancestor: Handle | undefined = node
        while (ancestor && !roots.has(ancestor)) ancestor = ancestor.parent
        if (!ancestor) throw Error(`UI SDK slot ${entry.slot} has no root`)
        const root = roots.get(ancestor)!
        if (entry.binding?.root !== root || (entry.changed && !entry.root)) {
          if (entry.binding) release(entry.binding, true)
          bind(node, entry, root)
        }
        entry.changed = false
      }
      for (const root of roots.values()) {
        if (!root.dirty) continue
        for (const binding of root.parts) render(binding)
        root.dirty = false
      }
      if (focus && host.alive(focus)) host.focus(focus)
      focus = undefined
    }

    function activate(binding: Binding, payload?: EventMap["click"]) {
      if (disabled(binding)) return { preventDefault: true }
      const event = Object.assign(new Event("click", { cancelable: true }), payload)
      accepted = false
      binding.events.click!(event)
      if (choice(binding)) focus = binding.node
      // A switch cancels the browser default even when the change succeeds.
      // The options callback, not defaultPrevented, decides whether to publish.
      if (!accepted) return { preventDefault: event.defaultPrevented }
      const result = host.notify(binding.node, "click", payload)
      return { preventDefault: event.defaultPrevented || (typeof result === "object" && result.preventDefault) }
    }

    return {
      attr(node, name, value) {
        if (!name.startsWith("ui:")) {
          if (name === "id") {
            if (value == null) ids.delete(node)
            else ids.set(node, value)
            const binding = entries.get(node)?.binding
            if (binding) binding.root.dirty = true
          }
          host.attr(node, name, value)
          return
        }
        const key = name.slice(3)
        if (key !== "root" && key !== "slot" && key !== "value" && key !== "max" && key !== "disabled") {
          throw Error(`Unknown UI SDK attribute: ${name}`)
        }
        let entry = entries.get(node)
        if (!entry) entries.set(node, entry = {})
        if (entry[key] !== (value ?? undefined)) {
          entry[key] = value ?? undefined
          entry.changed = true
        }
      },
      notify(node, ...event) {
        const binding = entries.get(node)?.binding
        if (binding?.events.click) {
          const [type, payload] = event
          if (type === "click") return activate(binding, payload)
          if (type === "blur" && space === binding) space = undefined
          if (type === "pointerdown" && binding.events.mousedown) {
            const mouse = Object.assign(new Event("mousedown", { cancelable: true }), payload)
            binding.events.mousedown(mouse)
            if (mouse.defaultPrevented) return { preventDefault: true }
          }
          if (type === "keydown" || type === "keyup") {
            const { key, isComposing, repeat, altKey, ctrlKey, metaKey, shiftKey } = payload
            const shortcut = isComposing || altKey || ctrlKey || metaKey
            if (type === "keyup" && key === " " && space === binding) {
              space = undefined
              if (!shortcut) activate(binding)
              return { preventDefault: true }
            }
            if (type === "keydown" && !shortcut && !disabled(binding)) {
              if (key === " " || key === "Enter") {
                if (!repeat) {
                  if (key === " ") space = binding
                  else activate(binding)
                }
                return { preventDefault: true }
              }
              const target = !shiftKey && choice(binding) && destination(binding, key, entries)
              if (target) {
                if (target !== binding) activate(target)
                return { preventDefault: true }
              }
            }
          }
        }
        return host.notify(node, ...event)
      },
      flush,
    }
  }
}

export const ui = createUI(definitions)
