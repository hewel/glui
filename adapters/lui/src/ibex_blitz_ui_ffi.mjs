import { ui } from "ibex-blitz:ui-sdk"
import { start as mount } from "./ibex_blitz_ffi.mjs"

export function start(component, props) {
  mount(component, props, ui)
}
