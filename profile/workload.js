// `workload` and `count` are fixed by the profiling harness before VM initialization.
const ops = []
let flip = false
globalThis.blitzTurn = function(type) {
  ops.length = 0
  if (type === "mount") {
    ops.push(["el", 1, "div"], ["insert", 0, 1, null])
    for (let i = 0; i < count; i++) {
      const id = i + 2
      ops.push(workload === "attr" ? ["el", id, "span"] : ["text", id, "row"], ["insert", 1, id, null])
    }
  } else if (type === "dispose") {
    ops.push(["remove", 1])
  } else {
    flip = !flip
    for (let i = 0; i < count; i++) {
      const id = i + 2
      switch (workload) {
        case "attr": ops.push(["attr", id, "class", flip ? "odd" : "even"]); break
        case "text": ops.push(["setText", id, (flip ? "one " : "two ") + i]); break
        case "mixed": ops.push(["setText", id, (flip ? "一 " : "二 ") + i + "\u{1F680}"]); break
        case "move": ops.push(["insert", 1, flip ? count + 1 - i : id, null]); break
      }
    }
  }
  return ops
}
