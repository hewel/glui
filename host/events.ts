import type { Handle } from "./tree.ts"

type Modifiers = { altKey: boolean; ctrlKey: boolean; shiftKey: boolean; metaKey: boolean }
type Pointer = Modifiers & {
  clientX: number; clientY: number; pageX: number; pageY: number; offsetX: number; offsetY: number
  button: number; buttons: number; pointerId: number; pointerType: "mouse" | "pen" | "touch"; isPrimary: boolean
}
type Key = Modifiers & { key: string; code: string; repeat: boolean; isComposing: boolean }
type Focus = { relatedTargetInside: boolean }
export type EventMap = {
  click: Pointer | undefined
  keydown: Key
  keyup: Key
  pointerdown: Pointer
  pointermove: Pointer
  pointerup: Pointer
  pointercancel: Pointer
  gotpointercapture: Pointer
  lostpointercapture: Pointer
  focus: Focus
  blur: Focus
  focusin: Focus
  focusout: Focus
  change: { checked: boolean; value: string }
  input: string
  scroll: { top: number; left: number; scrollWidth: number; scrollHeight: number; clientWidth: number; clientHeight: number }
}
export type EventName = keyof EventMap
export type EventResult = { handled?: boolean; preventDefault?: boolean; capturePointer?: boolean }
export type EventOptions = { preventDefault?: boolean | "always"; capturePointer?: boolean; synchronous?: boolean }
export type Notification = { [K in EventName]: [type: K, payload: EventMap[K]] }[EventName]
export type Notify = (node: Handle, ...event: Notification) => boolean | EventResult

type Binding = {
  handler: (payload: never) => void | EventResult
  options?: EventOptions
}
export type Listeners = Partial<Record<EventName, Binding>>

// Protocol v2: the low bits subscribe to native events; the corresponding high
// bits request a decision before Blitz's default action. The original three
// notifications are unconditional, including for bare blitzTurn applications.
const bits = {
  click: 1, keydown: 2, keyup: 4, pointerdown: 8, pointermove: 16, pointerup: 32,
  pointercancel: 64, gotpointercapture: 128, lostpointercapture: 256,
  focus: 512, blur: 1024, focusin: 2048, focusout: 4096,
  change: 0, input: 0, scroll: 0
} satisfies Record<EventName, number>

export function isEvent(name: string): name is EventName {
  return Object.hasOwn(bits, name)
}

export function subscriptions(write: (id: number, mask: number) => void) {
  function update(node: Handle, mask: number) {
    if ((node.mask ?? 0) === mask) return
    node.mask = mask
    write(node.id, mask | (node.extensionMask ?? 0))
  }

  function maskFor(names: readonly string[], synchronous: readonly string[]) {
    let mask = 0
    for (const name of names) {
      if (!isEvent(name)) throw Error(`Unsupported native event: ${name}`)
      if (name !== "click") mask |= bits[name]
    }
    for (const name of synchronous) {
      if (isEvent(name) && (bits[name] & 63)) mask |= bits[name] << 16
    }
    return mask
  }

  function watch(node: Handle, names: readonly string[], synchronous: readonly string[]) {
    update(node, maskFor(names, synchronous))
  }

  // Framework renderers can replace their listener set on every commit.
  function watchExtension(node: Handle, names: readonly EventName[], synchronous: readonly EventName[]) {
    const mask = maskFor(names, synchronous)
    if ((node.extensionMask ?? 0) === mask) return
    node.extensionMask = mask
    write(node.id, mask | (node.mask ?? 0))
  }

  function listen<K extends EventName>(node: Handle, name: K,
    handler: ((payload: EventMap[K]) => void | EventResult) | undefined, options?: EventOptions) {
    if (!isEvent(name)) throw Error(`Unsupported native event: ${name}`)
    if (handler) (node.listeners ??= {})[name] = { handler, options }
    else if (node.listeners) delete node.listeners[name]
    const bit = bits[name]
    if (!bit) return
    let mask = (node.mask ?? 0) & ~(bit | (bit << 16))
    if (handler) {
      if (name !== "click") mask |= bit
      if ((bit & 63) && (options?.synchronous || options?.preventDefault || options?.capturePointer)) mask |= bit << 16
    }
    update(node, mask)
  }

  function clearEvents(node: Handle) {
    node.listeners = undefined
    update(node, 0)
  }
  return { listen, clearEvents, watch, watchExtension }
}

export function deliver(node: Handle, ...[type, payload]: Notification): boolean | EventResult {
  const binding = node.listeners?.[type]
  if (!binding) return false
  const { options } = binding
  const result = binding.handler(payload as never)
  if (!options) return result ?? true
  const handled = result?.handled !== false
  return {
    handled,
    preventDefault: options.preventDefault === "always" || (handled && options.preventDefault === true) || result?.preventDefault,
    capturePointer: (handled && options.capturePointer) || result?.capturePointer
  }
}
