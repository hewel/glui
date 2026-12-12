import * as Effect from "effect/Effect"
import * as Exit from "effect/Exit"
import * as Scope from "effect/Scope"
import * as Renderer from "../../../ui/packages/ui/src/Renderer.ts"
import * as View from "../../../ui/packages/ui/src/View.ts"
import { CurrentExecutor } from "../../../ui/packages/ui/src/internal/executor.ts"
import { createHost, isEvent, type EventMap, type EventName, type EventResult, type Handle, type HostExtension } from "../host/index.ts"

type EventOptions = View.EventOptions & {
  readonly capturePointer?: boolean
  readonly synchronous?: boolean
}

/** Pass to `.on("pointerdown", handler, capturePointer)` to capture when handled. */
export const capturePointer: EventOptions = { capturePointer: true }

type Container<Msg> = View.ContainerBuilder<Msg, never, EventMap>

class Input<Msg, R = never> extends View.ElementBuilder<Msg, R, EventMap> {
  declare readonly "~With"?: Input<Msg, R | this["~Add"]>

  value(value: string | null | undefined): this {
    return this.prop("value", value)
  }

  checked(checked: boolean | null | undefined): this {
    return this.prop("checked", checked)
  }
}

const containers = ["button", "div", "h1", "h2", "header", "label", "main", "nav", "p", "section", "span"] as const

type Tags<Msg> = { readonly [K in (typeof containers)[number]]: View.Shorthand<Container<Msg>> } & {
  readonly input: Input<Msg>
}
interface Elements extends View.Elements {
  readonly Host: never
  readonly Tags: Tags<this["Msg"]>
}

export const blitz: View.Vocabulary<Elements> = {
  name: "blitz",
  tags: {
    ...Object.fromEntries(containers.map((tag) => [tag, View.shorthand(new View.ContainerBuilder(tag))])),
    input: new Input("input")
  }
}

type Element = Handle & {
  handlers?: Renderer.Events["handlers"]
  dispatch?: Renderer.Dispatch
  eventOptions?: Readonly<Record<string, EventOptions>>
}

const controlled = new Set(["value", "checked"])
const noEvents: readonly EventName[] = []

type Mount = (container: unknown) => Effect.Effect<unknown, never, Renderer.Renderer | Scope.Scope>

/** Mount an Effect UI root in a scope that closes when the native tree is disposed. */
export function start(mount: Mount, vocabulary: View.Vocabulary = blitz,
  mapScroll?: (viewport: EventMap["scroll"]) => unknown, extension?: HostExtension) {
  const native = createHost()
  const executor = { scheduler: undefined, schedule: native.schedule }
  let scope: Scope.Closeable
  const host: Renderer.Host<Element> = {
    elements: [vocabulary.name],
    controlled,
    runsMounts: false,
    createElement: native.element,
    createText: native.text,
    setText: native.setText,
    setAttr: native.attr,
    setProp: native.setProp,
    insertBefore: native.insert,
    remove: native.remove,
    parentOf: (node) => node.parent,
    nextOf: (node) => node.next,
    setEvents(node, handlers, dispatch, options) {
      node.handlers = handlers
      node.dispatch = dispatch
      node.eventOptions = options
      const names: EventName[] = []
      let synchronous: EventName[] | undefined
      for (const name in handlers) {
        if (!isEvent(name)) continue
        names.push(name)
        const declared: EventOptions | undefined = options[name]
        if (declared?.preventDefault || declared?.synchronous || (name === "pointerdown" && declared?.capturePointer)) {
          (synchronous ??= []).push(name)
        }
      }
      native.watch(node, names, synchronous ?? noEvents)
    },
    commit: native.commit
  }

  native.start({
    extension,
    mount() {
      scope = Scope.makeUnsafe()
      Effect.runSync(mount(native.root).pipe(
        Scope.provide(scope),
        Effect.provide(Renderer.layer(host)),
        Effect.provideService(CurrentExecutor, executor)
      ))
    },
    notify(node, ...[type, payload]) {
      const element: Element = node
      const handler = element.handlers?.[type]
      if (handler === undefined) return false
      const data = mapScroll && type === "scroll" ? mapScroll(payload) : payload
      const declared = element.eventOptions?.[type]
      if (!declared?.preventDefault && !(type === "pointerdown" && declared?.capturePointer)) {
        element.dispatch!(type, handler, data)
        return true
      }

      const result: EventResult = {}
      if (declared.preventDefault === "always") result.preventDefault = true
      element.dispatch!(type, handler, data, (options: EventOptions) => {
        if (options.preventDefault === true) result.preventDefault = true
        if (type === "pointerdown" && options.capturePointer) result.capturePointer = true
      })
      return result
    },
    dispose() { Effect.runSync(Scope.close(scope, Exit.void)) }
  })
}
