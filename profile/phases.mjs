import { readFileSync, writeFileSync } from "node:fs"

const turns = readFileSync("build/phases.jsonl", "utf8").trim().split("\n").map(JSON.parse)
const median = (values) => {
  const sorted = values.toSorted((a, b) => a - b)
  return (sorted[Math.floor((sorted.length - 1) / 2)] + sorted[Math.floor(sorted.length / 2)]) / 2
}

const samples = []
for (const [key, turnsForRun] of Object.entries(Object.groupBy(turns, (t) => `${t.case}/${t.action}/${t.run}`))) {
  const plain = turnsForRun.find((t) => t.bundle === "dashboard-plain")
  const base = turnsForRun.find((t) => t.bundle === "dashboard")
  const coarse = turnsForRun.find((t) => t.phases?.probe === "phases")
  const fine = turnsForRun.find((t) => t.phases?.probe === "host")
  if (turnsForRun.length !== 4 || !plain || !base || !coarse || !fine || turnsForRun.some((t) => t.ops !== base.ops)) {
    throw Error(`Unmatched probe turn: ${key}`)
  }
  const { update, view, rows, data, patch } = coarse.phases
  const { calls, elements, host, clock } = fine.phases
  const other = coarse.js - update - view - rows - data - patch
  if (other < -3 || [update, view, rows, data, patch, host, clock].some((n) => !Number.isFinite(n) || n < 0)) {
    throw Error(`Invalid exclusive intervals: ${key}`)
  }
  if (base.action === "sort" && !(data && view && patch && elements && calls && (base.case.startsWith("list-") || rows))) {
    throw Error(`Missing sort probes: ${key}`)
  }
  // The coarse patch includes Host. Only the nested estimate comes from the
  // expensive probe. Never use that replica's JS total for phase attribution.
  samples.push({
    key: `${base.case}/${base.action}`, ops: base.ops, elements, calls, built: fine.phases.built,
    views: fine.phases.views.length, cold: base.cold, plain_js: plain.js, js: base.js,
    update, data, view: view + rows, of_view_rows: rows,
    patch, of_patch_host_est: host - clock, other,
    bridge: base.bridge, replay: base.replay, layout: base.layout, paint: base.paint, total: base.total,
    coarse_delta: coarse.js - base.js, detailed_delta: fine.js - base.js
  })
}

const columns = Object.keys(samples[0]).slice(1)
const counts = new Set(["ops", "elements", "calls", "built", "views"])
const lines = [["case/action", "pairs", ...columns.map((k) => counts.has(k) ? k : `${k}_us`)].join(",")]
for (const [key, group] of Object.entries(Object.groupBy(samples, (s) => s.key))) {
  const values = columns.map((k) => {
    const n = median(group.map((s) => s[k]))
    return counts.has(k) ? n : (n / 1000).toFixed(3)
  })
  lines.push([key, group.length, ...values].join(","))
}
const csv = lines.join("\n") + "\n"
writeFileSync("build/phases.csv", csv)
console.log(`Medians; of_* are subsets. Raw ns: build/phases.jsonl; summary: build/phases.csv\n${csv}`)
