import type { EventMap, EventResult } from "../../../host/index.ts"
import type { StyleInput } from "lusx-ts"
import { common, project } from "../appearance.ts"

export type Props = {
  [K in keyof EventMap]?: (value: EventMap[K]) => void | EventResult
} & {
  sx?: StyleInput
  [name: string]: string | number | boolean | StyleInput | ((value: never) => void | EventResult)
}
export type Child = View | string | false | null | undefined
export type View = { tag: string; props: Props; children: Child[] }
export interface Context {
  focus(id: string): void
  scroll(id: string, top: number): void
  onDispose(cleanup: () => void): void
}
/** Allocate per selection. Events patch the existing view after each action. */
export type Demo = (context: Context) => () => View

export function h(tag: string, props: Props, ...children: Child[]): View {
  const projected = project(tag, props.type, props.sx)
  if (!projected) return { tag, props, children }
  const { sx, ...native } = props
  return { tag, props: Object.assign(native, projected), children }
}
export function stack(...children: Child[]) { return h("div", { sx: common.stack }, ...children) }
export function row(...children: Child[]) { return h("div", { sx: common.row }, ...children) }
export function hint(text: string) { return h("p", { sx: common.hint }, text) }
export function status(text: string, sx?: StyleInput) {
  return h("p", { id: "demo-status", role: "status", sx: sx ? [common.status, sx] : common.status }, text)
}
export function button(id: string, label: string, click: () => void, props: Props = {}) {
  return h("button", { type: "button", id, click, ...props }, label)
}
export function input(id: string, label: string, value: string, input: (value: string) => void, props: Props = {}) {
  return h("input", { id, type: "text", "aria-label": label, placeholder: label, value, input, ...props })
}
