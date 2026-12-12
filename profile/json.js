{
  const turn = globalThis.blitzTurn
  globalThis.blitzTurn = function(encoded) {
    const r = JSON.parse(encoded)
    return JSON.stringify(r.type === "scroll"
      ? turn(r.type, r.id, r.value.top, r.value.height)
      : turn(r.type, r.id, r.value))
  }
}
