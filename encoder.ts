declare const BLITZ_STYLE_OPS: boolean

export type Op =
  | ["el", id: number, tag: string]
  | ["text" | "setText", id: number, text: string]
  | ["attr" | "var", id: number, name: string, value: string | null]
  | ["insert", parent: number, id: number, before: number | null]
  | ["remove", id: number]
  | ["styleId", id: number, style: number]

export function encoder() {
  const ops: Op[] = []
  return {
    get length() { return ops.length },
    begin(_words?: Uint32Array) { ops.length = 0 },
    el(id: number, tag: string) { ops.push(["el", id, tag]) },
    text(id: number, text: string) { ops.push(["text", id, text]) },
    setText(id: number, text: string) { ops.push(["setText", id, text]) },
    attr(id: number, name: string, value: string | null) {
      if (typeof BLITZ_STYLE_OPS === "undefined" || !BLITZ_STYLE_OPS) {
        ops.push(["attr", id, name, value])
      } else if (name === "blitz:style-id") {
        if (value === null) ops.push(["attr", id, "class", null])
        else {
          const style = Number(value)
          if (!Number.isSafeInteger(style) || style < 0 || String(style) !== value) throw Error("Invalid style ID")
          ops.push(["styleId", id, style])
        }
      } else ops.push([name.startsWith("--") ? "var" : "attr", id, name, value])
    },
    insert(parent: number, id: number, before: number | null) { ops.push(["insert", parent, id, before]) },
    remove(id: number) { ops.push(["remove", id]) },
    finish() { return ops }
  }
}
