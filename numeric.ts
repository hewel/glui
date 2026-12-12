import { EL, TEXT, SET_TEXT, ATTR, INSERT, REMOVE, tagId, attrId, type NumericOp } from "./build/schema.ts"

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
    finish() { return ops }
  }
}
