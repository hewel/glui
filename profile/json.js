{
  const turn = globalThis.blitzTurn
  globalThis.blitzTurn = function(encoded) {
    const r = JSON.parse(encoded)
    return JSON.stringify(turn(r.type, r.id, r.value, r.synchronous))
  }
}
