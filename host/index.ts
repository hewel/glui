import type { Op } from "../encoder.ts"
import { createScheduler } from "./scheduler.ts"
import { createTree, type Handle } from "./tree.ts"

export type { Handle } from "./tree.ts"

type Notification = "click" | "input" | "scroll"
type TurnArgs =
  | [type: "mount" | "click" | "dispose", id: number, value?: undefined, height?: undefined, words?: Uint32Array]
  | [type: "input", id: number, value: string, height?: undefined, words?: Uint32Array]
  | [type: "scroll", id: number, top: number, height: number, words?: Uint32Array]
type Task = () => void

interface Lifecycle {
  mount: Task
  dispose: Task
  /** Wrap one native action in the framework's synchronous update boundary. */
  run?: (action: Task) => void
  /** Renderers with opaque handler records can dispatch them without wrapping each listener. */
  notify?: (node: Handle, type: Notification, payload: unknown) => boolean
}

declare global {
  var blitzTurn: (...args: TurnArgs) => Op[]
}

const sync = (action: Task) => action()

/** One host per application realm. Each adapter owns only its renderer and listeners. */
export function createHost() {
  const tree = createTree()
  const { ops, nodes } = tree
  const scheduler = createScheduler(ops)

  function start({ mount, dispose, run = sync, notify }: Lifecycle) {
    let mounted = false
    globalThis.blitzTurn = (...[type, id, value, height, words]) => {
      ops.begin(words)
      scheduler.begin()
      switch (type) {
        case "mount":
          if (mounted) throw Error("Already mounted")
          mounted = true
          run(mount)
          break
        case "dispose":
          if (mounted) run(dispose)
          mounted = false
          break
        case "click":
        case "input":
        case "scroll": {
          const target = nodes.get(id)
          if (!target) break
          // Native default actions have already run. Only the innermost listener receives a notification.
          run(() => {
            if (notify) {
              const payload = type === "scroll" ? { top: value, height } : value
              for (let node: Handle | undefined = target; node; node = node.parent) {
                if (notify(node, type, payload)) break
              }
              return
            }
            let node: Handle | undefined = target
            while (node && !node[type]) node = node.parent
            if (!node) return
            if (type === "input") node.input!(value)
            else if (type === "scroll") node.scroll!({ top: value, height })
            else node.click!()
          })
          break
        }
        default: throw Error("Unknown host event")
      }
      scheduler.settle()
      return ops.finish()
    }
  }

  return {
    root: tree.root, element: tree.element, text: tree.text, marker: tree.marker,
    setText: tree.setText, attr: tree.attr, insert: tree.insert, remove: tree.remove, clear: tree.clear,
    schedule: scheduler.schedule, commit: scheduler.commit, start
  }
}
