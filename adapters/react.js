import Reconciler from "react-reconciler"
import { ConcurrentRoot, DefaultEventPriority, NoEventPriority } from "react-reconciler/constants"
import { createHost, isEvent } from "../host/index.ts"

const host = createHost()

const noop = () => {}
const no = () => false
const empty = () => null
const identity = (value) => value
const context = {}
let priority = NoEventPriority

function setProp(node, name, value) {
  if (name === "children") return
  if (isEvent(name)) {
    if (typeof value === "function") host.listen(node, name, value)
    else host.listen(node, name, value?.handler, value)
  } else if (name === "value") {
    host.setProp(node, name, value)
  } else if (name === "checked") {
    // Existing native-style callers also express checkedness with a presence attribute.
    host.setProp(node, name, typeof value === "string" ? true : value)
  } else {
    host.attr(node, name.startsWith("attr:") ? name.slice(5) : name,
      typeof value === "boolean" ? value ? "" : null : value ?? null)
  }
}

function createInstance(tag, props) {
  const node = host.element(tag)
  for (const name in props) {
    if (props[name] != null) setProp(node, name, props[name])
  }
  return node
}

function commitUpdate(node, _tag, previous, next) {
  for (const name in previous) {
    if (previous[name] != null && !(name in next)) setProp(node, name, null)
  }
  for (const name in next) {
    if (next[name] !== previous[name]) setProp(node, name, next[name])
  }
}

// Reconciler 0.34 first requires Scheduler inside its factory. Scheduler 0.28
// captures setImmediate at initialization; keep its real queue, but service its
// wakeups on the current Blitz turn instead of a platform event loop.
function createReconciler() {
  const previousImmediate = Object.getOwnPropertyDescriptor(globalThis, "setImmediate")
  globalThis.setImmediate = host.schedule
  try {
    return Reconciler({
      rendererVersion: "19.3.1",
      rendererPackageName: "ibex-blitz-react",
      isPrimaryRenderer: true,
      supportsMutation: true,
      supportsPersistence: false,
      supportsHydration: false,
      supportsMicrotasks: true,
      scheduleMicrotask: host.schedule,
      noTimeout: -1,
      scheduleTimeout() { throw new Error("Blitz React does not support delayed commits") },
      cancelTimeout: noop,
      getRootHostContext: () => context,
      getChildHostContext: identity,
      getPublicInstance: identity,
      prepareForCommit: empty,
      resetAfterCommit: host.commit,
      shouldSetTextContent: no,
      finalizeInitialChildren: no,
      createInstance,
      createTextInstance: host.text,
      appendInitialChild: host.insert,
      appendChild: host.insert,
      appendChildToContainer: host.insert,
      insertBefore: host.insert,
      insertInContainerBefore: host.insert,
      removeChild: (_parent, child) => host.remove(child),
      removeChildFromContainer: (_parent, child) => host.remove(child),
      clearContainer: host.clear,
      commitUpdate,
      commitTextUpdate: (node, _previous, next) => host.setText(node, next),
      detachDeletedInstance: noop,
      maySuspendCommit: no,
      maySuspendCommitOnUpdate: no,
      maySuspendCommitInSyncRender: no,
      shouldAttemptEagerTransition: no,
      getCurrentUpdatePriority: () => priority,
      setCurrentUpdatePriority: (value) => { priority = value },
      resolveUpdatePriority: () => priority || DefaultEventPriority,
      NotPendingTransition: null,
    })
  } finally {
    if (previousImmediate === undefined) delete globalThis.setImmediate
    else Object.defineProperty(globalThis, "setImmediate", previousImmediate)
  }
}

const renderer = createReconciler()

function reportError(error) {
  // React catches errors thrown in its error callbacks. Rethrow outside reconciliation.
  host.schedule(() => { throw error })
}

export function start(element, extension) {
  let container
  host.start({
    extension,
    mount() {
      container = renderer.createContainer(
        host.root, ConcurrentRoot, null, false, null, "", reportError, reportError, reportError, null
      )
      renderer.updateContainerSync(element, container, null, null)
    },
    dispose() {
      renderer.updateContainerSync(null, container, null, null)
      container = undefined
    },
    run: renderer.flushSyncFromReconciler
  })
}
