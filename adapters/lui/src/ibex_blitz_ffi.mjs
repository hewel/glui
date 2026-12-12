import { createHost, isEvent } from "ibex-blitz:host"
import { isEqual, List$isNonEmpty } from "./gleam.mjs"
import { Option$None$const as none, Some } from "../gleam_stdlib/gleam/option.mjs"
import { empty_resolved } from "../lui/lui/head.mjs"
import { mount_root } from "../lui/lui/internal/runtime.mjs"
import {
  CommentNode, ElementNode, Host, TextNode, default_mount_options, dispose, with_on_error
} from "../lui/lui/renderer.mjs"
import {
  CheckedPayload, EventPayload$EmptyPayload$const as emptyPayload, FocusPayload, InputPayload,
  KeyPayload, ModalProp, PointerPayload, PreventAlways, PreventOnHandled, ScrollPayload
} from "../lui/lui/view.mjs"

const element = new ElementNode()
const text = new TextNode()
const comment = new CommentNode()
const option = (node) => node === undefined ? none : new Some(node)
const synchronous = { synchronous: true }
const unhandled = { handled: false }
const emptyHead = empty_resolved()
const options = with_on_error(default_mount_options(), (path, phase, detail) => {
  throw Error(`Lui ${phase} at ${path}: ${detail}`)
})

function unsupported(feature) {
  return () => { throw Error(`Ibex+Blitz Lui does not support ${feature}`) }
}

function pointer(event) {
  const payload = new PointerPayload(
    event.clientX, event.clientY, event.pageX, event.pageY, event.button, event.buttons,
    event.pointerId, event.pointerType, event.isPrimary,
    event.altKey, event.ctrlKey, event.metaKey, event.shiftKey
  )
  // Lui's PointerPayload has no offset fields; pointer_offset exposes native offsets.
  payload.offsetX = event.offsetX
  payload.offsetY = event.offsetY
  return payload
}

function key(event) {
  return new KeyPayload(
    event.key, event.code, event.repeat, event.isComposing,
    event.altKey, event.ctrlKey, event.metaKey, event.shiftKey
  )
}

const focus = ({ relatedTargetInside }) => new FocusPayload(relatedTargetInside)
const payloadFor = {
  click: (event) => event === undefined ? emptyPayload : pointer(event),
  pointerdown: pointer, pointermove: pointer, pointerup: pointer, pointercancel: pointer,
  gotpointercapture: pointer, lostpointercapture: pointer,
  keydown: key, keyup: key,
  focus, blur: focus, focusin: focus, focusout: focus,
  input: (value) => new InputPayload(value, none, "", false),
  change: ({ checked, value }) => new CheckedPayload(checked, value),
  scroll: ({ top, left, scrollHeight, scrollWidth, clientHeight, clientWidth }) =>
    new ScrollPayload(top, left, scrollHeight, scrollWidth, clientHeight, clientWidth)
}

export function pointer_offset(payload) {
  if (!(payload instanceof PointerPayload) || payload.offsetX === undefined) return none
  return new Some([payload.offsetX, payload.offsetY])
}

function rendererFor(host) {
  const rawStyles = new WeakMap()
  const properties = new WeakMap()
  const dirty = new Set()

  function attr(node, name, value) {
    if (name === "style") {
      if (value === null) rawStyles.delete(node)
      else rawStyles.set(node, value)
      if (properties.has(node) || dirty.has(node)) {
        dirty.add(node)
        return
      }
    }
    host.attr(node, name, value)
  }

  function setStyle(node, name, value) {
    if (value === "") return removeStyle(node, name)
    let styles = properties.get(node)
    if (styles === undefined) properties.set(node, styles = new Map())
    styles.set(name, value)
    dirty.add(node)
  }

  function removeStyle(node, name) {
    const styles = properties.get(node)
    if (!styles?.delete(name)) return
    if (styles.size === 0) properties.delete(node)
    dirty.add(node)
  }

  function commit() {
    // Blitz consumes one style attribute; Lui patches individual declarations.
    // Coalesce them and skip nodes removed before the commit.
    for (const node of dirty) {
      let ancestor = node
      while (ancestor.parent !== undefined) ancestor = ancestor.parent
      if (ancestor !== host.root) continue
      const styles = properties.get(node)
      const raw = rawStyles.get(node)
      if (styles === undefined) {
        host.attr(node, "style", raw ?? null)
        continue
      }
      let css = raw ? raw.trimEnd() : ""
      if (css !== "" && !css.endsWith(";")) css += ";"
      for (const [name, value] of styles) css += `${css === "" ? "" : " "}${name}: ${value};`
      host.attr(node, "style", css)
    }
    dirty.clear()
    host.commit()
  }

  function setProp(node, name, value) {
    if (value instanceof ModalProp) throw Error("Ibex+Blitz Lui does not support modal dialogs")
    host.setProp(node, name, value[0])
  }

  function bind(node, name, options, callback) {
    const convert = isEvent(name) && payloadFor[name]
    if (!convert) throw Error(`Unsupported native Lui event: ${name}`)
    if (List$isNonEmpty(options.drag_data) || List$isNonEmpty(options.drop_accepts)
      || options.effect_allowed || options.drop_effect) {
      throw Error(`Unsupported native Lui drag/drop options: ${name}`)
    }
    const sync = options.prevent_default instanceof PreventAlways
      || options.prevent_default instanceof PreventOnHandled || options.capture_pointer
    // Registration options merge all handlers on a node; only the dispatch result
    // knows whether the handler that requested cancellation actually handled it.
    host.listen(node, name, (payload) => {
      const { handled, prevent_default, capture_pointer } = callback(convert(payload))
      const preventDefault = prevent_default instanceof PreventAlways
        || (handled && prevent_default instanceof PreventOnHandled)
      const capturePointer = handled && capture_pointer
      if (preventDefault || capturePointer) return { handled, preventDefault, capturePointer }
      return handled ? undefined : unhandled
    }, sync ? synchronous : undefined)
  }

  return new Host(
    host.element, unsupported("SVG"), host.text, host.marker, unsupported("KeepAlive parking"), host.setText,
    (node, value) => host.attr(node, "class", value || null), attr, (node, name) => attr(node, name, null),
    setStyle, removeStyle, setProp, host.removeProp,
    bind, (node, name) => host.listen(node, name, undefined), host.clearEvents, none,
    (parent, node, before) => host.insert(parent, node, before[0]), host.insert,
    (_parent, node) => host.remove(node), host.clear,
    (node) => option(node.first), (node) => option(node.next), (node) => option(node.parent),
    (node) => node.id < 0 ? comment : node === host.root || node.tag ? element : text,
    (node) => node === host.root ? "div" : node.tag ?? "",
    (head) => { if (!isEqual(head, emptyHead)) throw Error("Ibex+Blitz Lui does not support document head") },
    commit, false, true, none, new Some(host.schedule), commit
  )
}

export function start(component, props, extension) {
  const host = createHost()
  const renderer = rendererFor(host)
  let mounted
  host.start({
    extension,
    mount() { mounted = mount_root(renderer, host.root, component, props, options) },
    dispose() { dispose(mounted); mounted = undefined }
  })
}
