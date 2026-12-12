import type { Op } from "../encoder.ts"
import { deliver, subscriptions, type EventMap, type EventName, type Notification, type Notify } from "./events.ts"
import { createScheduler } from "./scheduler.ts"
import { createTree, type Handle } from "./tree.ts"

export type { Handle } from "./tree.ts"
export { isEvent, type EventMap, type EventName, type EventOptions, type EventResult } from "./events.ts"

type Task = () => void
interface Lifecycle {
  mount: Task
  dispose: Task
  /** Wrap one native action in the framework's synchronous update boundary. */
  run?: (action: Task) => void
  /** Opaque renderer records need not allocate a closure per listener. */
  notify?: Notify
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

  function start({ mount, dispose, run = sync, notify = deliver }: Lifecycle) {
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
            const result = notify(node, ...[type, payload] as Notification)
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
      // The reply is metadata about this event, not a mutation the renderer must commit.
      if (decision) ops.decide(listener, decision)
      return ops.finish()
    }
  }

  return { ...tree, ...subscriptions(ops.listen), schedule: scheduler.schedule, commit: scheduler.commit, start }
}
