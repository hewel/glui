// Only the profiler wraps the application. Keep both timers and the outer envelope identical.
{
  const json = globalThis.blitzJson
  const micro = globalThis.blitzMicro
  const dispatch = globalThis.blitzTurn
  const phases = globalThis.blitzReadPhases
  globalThis.blitzTurn = function(type, id, value, height, words) {
    if (json) {
      const request = JSON.parse(type)
      type = request.type
      id = request.id
      value = request.value
      if (type === "scroll") {
        height = value.height
        value = value.top
      }
    }
    const start = performance.now()
    const ops = dispatch(type, id, value, height, words)
    const rendered = performance.now()
    const result = json ? JSON.stringify(ops) : ops
    const encoded = performance.now()
    if (phases) return [result, rendered - start, encoded - rendered, phases()]
    // Synthetic turns do nothing but emit commands. Include the writer itself,
    // not just JSON.stringify, in the transport comparison.
    return micro ? [result, 0, encoded - start] : [result, rendered - start, encoded - rendered]
  }
}
