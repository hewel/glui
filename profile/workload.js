import { encoder } from "../encoder.ts"
const { workload, count } = JSON.parse(globalThis.blitzPayload)
const ops = encoder()
let flip = false
globalThis.blitzTurn = function(type, target, value, synchronous, words) {
  ops.begin(words)
  if (type === "mount") {
    ops.el(1, "div")
    ops.insert(0, 1, null)
    for (let i = 0; i < count; i++) {
      const id = i + 2
      if (workload === "attr") ops.el(id, "span")
      else ops.text(id, "row")
      ops.insert(1, id, null)
    }
  } else if (type === "dispose") {
    ops.remove(1)
  } else {
    flip = !flip
    for (let i = 0; i < count; i++) {
      const id = i + 2
      switch (workload) {
        case "attr": ops.attr(id, "class", flip ? "odd" : "even"); break
        case "text": ops.setText(id, (flip ? "one " : "two ") + i); break
        case "mixed": ops.setText(id, (flip ? "一 " : "二 ") + i + "\u{1F680}"); break
        case "move": ops.insert(1, flip ? count + 1 - i : id, null); break
      }
    }
  }
  return ops.finish()
}
