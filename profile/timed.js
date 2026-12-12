// Only the profiler wraps the application. Keep both timers and the outer envelope identical.
{
  const dispatch = globalThis.blitzTurn
  globalThis.blitzTurn = function(type, id, value, height) {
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
    const ops = dispatch(type, id, value, height)
    const rendered = performance.now()
    const result = json ? JSON.stringify(ops) : ops
    const encoded = performance.now()
    return [result, rendered - start, encoded - rendered]
  }
}
