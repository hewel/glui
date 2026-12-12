import type { Op } from "../encoder.ts"
import { deliver, subscriptions, type EventMap, type EventName, type Notification, type Notify } from "./events.ts"
import { createScheduler } from "./scheduler.ts"
import { createTree, type Handle } from "./tree.ts"

export type { Handle } from "./tree.ts"
export { isEvent, type EventMap, type EventName, type EventOptions, type EventResult } from "./events.ts"

type Task = () => void

type SetAttribute = (node: Handle, name: string, value?: string | null) => void

export type HostExtension = (host: {
  /** An extension may own the descendants of an otherwise empty renderer node. */
  tree: Omit<ReturnType<typeof createTree>, "nodes" | "ops">
  listen: ReturnType<typeof subscriptions>["listen"]
  attr: SetAttribute
  focus: (node: Handle) => void
  watch: (node: Handle, names: readonly EventName[], synchronous: readonly EventName[]) => void
  alive: (node: Handle) => boolean
  notify: Notify
}) => {
  attr: SetAttribute
  notify: Notify
  flush: (disposing: boolean) => void
}

interface Lifecycle {
  mount: Task
  dispose: Task
  /** Wrap one native action in the framework's synchronous update boundary. */
  run?: (action: Task) => void
  /** Opaque renderer records need not allocate a closure per listener. */
  notify?: Notify
  extension?: HostExtension
}

declare global {
  var blitzTurn: (type: EventName | "mount" | "dispose", id: number,
    value?: EventMap[EventName] | number | null, synchronous?: boolean, words?: Uint32Array) => Op[]
}

const sync = (action: Task) => action()

/** One host per application realm. Each adapter owns only its renderer and listeners. */
export function createHost() {
  const { nodes, ops, ...tree } = createTree()
  const scheduler = createScheduler(ops)

  const { watchExtension, ...events } = subscriptions(ops.listen)
  let attr = tree.attr

  function start({ mount, dispose, run = sync, notify = deliver, extension }: Lifecycle) {
    const hooks = extension?.({
      tree, listen: events.listen, attr: tree.attr, focus: tree.focus, watch: watchExtension,
      alive: (node) => nodes.has(node.id), notify,
    })
    attr = hooks?.attr ?? tree.attr
    const dispatch = hooks?.notify ?? notify
    let mounted = false
    globalThis.blitzTurn = (type, id, value, synchronous, words) => {
      ops.begin(words)
      scheduler.begin()
      let listener = 0, decision = 0
      if (type === "mount") {
        if (mounted) throw Error("Already mounted")
        mounted = true
        run(mount)
      } else if (type === "dispose") {
        if (mounted) run(dispose)
        mounted = false
      } else {
        const target = nodes.get(id)
        if (target) run(() => {
          const bubbles = type !== "scroll" && type !== "focus" && type !== "blur"
          const focus = type === "focus" || type === "blur" || type === "focusin" || type === "focusout"
          const related = focus && typeof value === "number" ? nodes.get(value) : undefined
          for (let node: Handle | undefined = target; node; node = bubbles ? node.parent : undefined) {
            let payload = value
            if (focus) {
              let other = related
              while (other && other !== node) other = other.parent
              payload = { relatedTargetInside: other === node }
            }
            const result = dispatch(node, ...[type, payload] as Notification)
            if (result === false) continue
            if (result === true) break
            if (synchronous) {
              if (result.preventDefault) {
                listener = node.id
                decision |= 1
              }
              if (result.capturePointer && type === "pointerdown" && result.handled !== false) {
                listener = node.id
                decision |= 2
              }
            }
            if (result.handled !== false) break
          }
        })
      }
      scheduler.settle()
      // Resolve parts against the final tree, never a transient keyed move.
      hooks?.flush(type === "dispose")
      // The reply is metadata about this event, not a mutation the renderer must commit.
      if (decision) ops.decide(listener, decision)
      return ops.finish()
    }
  }

  return {
    ...tree, ...events, schedule: scheduler.schedule, commit: scheduler.commit, start,
    attr(node: Handle, name: string, value?: string | null) { attr(node, name, value) },
  }
}
