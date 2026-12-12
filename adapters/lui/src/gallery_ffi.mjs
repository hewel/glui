import { editor, posterAttrs as poster, chipAttrs as chip } from "ibex-blitz:appearance"
export { barClass } from "ibex-blitz:appearance"
import { galleryUI } from "ibex-blitz:gallery"
import { start as mount } from "./ibex_blitz_ffi.mjs"

export function start(component) {
  mount(component, undefined, galleryUI)
}

export function skin(part) {
  if (!Object.hasOwn(editor, part)) throw new Error(`Unknown Gallery style: ${part}`)
  return editor[part]
}

function painted({ class: name, style }) { return [name, style] }
export function posterAttrs(hex) { return painted(poster(hex)) }
export function chipAttrs(hex) { return painted(chip(hex)) }
