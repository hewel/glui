// Only used in the diagnostic realms. Child views can run inside parent patches.
let active
let elapsed = 0
let detailed = false
export let stats = empty()

function empty() {
  return { update: 0, data: 0, view: 0, rows: 0, patch: 0, host: 0, clock: 0, calls: 0, elements: 0, views: [], built: 0 }
}

export function measurePhase(name, run) {
  const parent = active
  const prior = elapsed
  active = name
  const start = performance.now()
  try {
    return run()
  } finally {
    const duration = performance.now() - start
    stats[name] += duration - (elapsed - prior)
    elapsed = prior + duration
    active = parent
  }
}

// Per-call clocks distort large batches. Run them in a separate replica, using
// an adjacent empty interval to estimate the cost of the second clock read.
export function timeHost(host) {
  detailed = true
  const wrapped = { ...host }
  for (const key of Object.keys(host)) {
    const method = host[key]
    if (typeof method !== "function") continue
    wrapped[key] = (a, b, c, d) => {
      if (active !== "patch") return method(a, b, c, d)
      const before = performance.now()
      const start = performance.now()
      const result = method(a, b, c, d)
      const end = performance.now()
      stats.host += end - start
      stats.clock += start - before
      stats.calls++
      return result
    }
  }
  return wrapped
}

// Called outside the JS turn timer. Use the same nanoseconds as Trial::measure.
globalThis.blitzReadPhases = () => {
  if (active !== undefined) throw Error("Unbalanced dashboard phase")
  for (const key of ["update", "data", "view", "rows", "patch", "host", "clock"]) {
    stats[key] = Math.round(stats[key] * 1e6)
  }
  const sample = JSON.stringify({ probe: detailed ? "host" : "phases", ...stats })
  stats = empty()
  elapsed = 0
  return sample
}
