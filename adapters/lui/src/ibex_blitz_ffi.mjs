import { createHost } from "ibex-blitz:host"
import { isEqual } from "./gleam.mjs"
import { Option$None$const as none, Some } from "../gleam_stdlib/gleam/option.mjs"
import { empty_resolved } from "../lui/lui/head.mjs"
import { mount_root } from "../lui/lui/internal/runtime.mjs"
import {
  CommentNode, ElementNode, Host, TextNode, default_mount_options, dispose, with_on_error
} from "../lui/lui/renderer.mjs"
import { EmptyPayload, InputPayload, ScrollPayload, default_event_options } from "../lui/lui/view.mjs"

const element = new ElementNode()
const text = new TextNode()
const comment = new CommentNode()
const click = new EmptyPayload()
const option = (node) => node === undefined ? none : new Some(node)
const eventDefaults = default_event_options()
const emptyHead = empty_resolved()
const options = with_on_error(default_mount_options(), (path, phase, detail) => {
  throw Error(`Lui ${phase} at ${path}: ${detail}`)
})

function unsupported(feature) {
  return () => { throw Error(`Ibex+Blitz Lui does not support ${feature}`) }
}

function bind(node, name, options, callback) {
  if (!isEqual(options, eventDefaults)) throw Error(`Unsupported native Lui event options: ${name}`)
  switch (name) {
    case "click": node.click = () => callback(click); break
    case "input": node.input = (value) => callback(new InputPayload(value, none, "", false)); break
    case "scroll": node.scroll = ({ top, height }) => callback(new ScrollPayload(top, 0, 0, 0, height, 0)); break
    default: throw Error(`Unsupported native Lui event: ${name}`)
  }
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

  return new Host(
    host.element, unsupported("SVG"), host.text, host.marker, unsupported("KeepAlive parking"), host.setText,
    (node, value) => host.attr(node, "class", value || null), attr, (node, name) => attr(node, name, null),
    setStyle, removeStyle, unsupported("DOM properties"), unsupported("DOM properties"),
    bind, (node, name) => { node[name] = undefined }, (node) => { node.click = node.input = node.scroll = undefined }, none,
    (parent, node, before) => host.insert(parent, node, before[0]), host.insert,
    (_parent, node) => host.remove(node), host.clear,
    (node) => option(node.first), (node) => option(node.next), (node) => option(node.parent),
    (node) => node.id < 0 ? comment : node === host.root || node.tag ? element : text,
    (node) => node === host.root ? "div" : node.tag ?? "",
    (head) => { if (!isEqual(head, emptyHead)) throw Error("Ibex+Blitz Lui does not support document head") },
    commit, false, false, none, new Some(host.schedule), commit
  )
}

export function start(component, props) {
  const host = createHost()
  const renderer = rendererFor(host)
  let mounted
  host.start({
    mount() { mounted = mount_root(renderer, host.root, component, props, options) },
    dispose() { dispose(mounted); mounted = undefined }
  })
}
