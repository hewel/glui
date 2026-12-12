import { EL, TEXT, SET_TEXT, ATTR, INSERT, REMOVE, PROP, SCROLL_TO, FOCUS, SCROLL_INTO_VIEW, LISTEN, DECIDE, tagId, attrId, type NumericOp } from "./build/schema.ts"

export function encoder() {
  const ops: NumericOp[] = []
  return {
    get length() { return ops.length },
    begin() { ops.length = 0 },
    el(id: number, tag: string) { ops.push([EL, id, tagId(tag)]) },
    text(id: number, text: string) { ops.push([TEXT, id, text]) },
    setText(id: number, text: string) { ops.push([SET_TEXT, id, text]) },
    attr(id: number, name: string, value: string | null) { ops.push([ATTR, id, attrId(name), value]) },
    insert(parent: number, id: number, before: number | null) { ops.push([INSERT, parent, id, before]) },
    remove(id: number) { ops.push([REMOVE, id]) },
    prop(id: number, name: string, value: string | null) { ops.push([PROP, id, name, value]) },
    scrollTo(id: number, x: number, y: number) { ops.push([SCROLL_TO, id, x, y]) },
    focus(id: number) { ops.push([FOCUS, id]) },
    scrollIntoView(id: number) { ops.push([SCROLL_INTO_VIEW, id]) },
    listen(id: number, mask: number) { ops.push([LISTEN, id, mask]) },
    decide(id: number, flags: number) { ops.push([DECIDE, id, flags]) },
    finish() { return ops }
  }
}
