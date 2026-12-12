import { readFileSync, writeFileSync } from "node:fs"

const rows = readFileSync("build/turns.jsonl", "utf8").trim().split("\n").map(JSON.parse)
const output = []
const percentile = (values, p) => values.toSorted((a, b) => a - b)[Math.ceil(p * values.length) - 1]
const us = (n) => n == null ? "" : (n / 1000).toFixed(3)
const phases = ["cold", "request", "call", "js", "encode", "decode", "preflight", "replay", "layout", "paint", "total"]
const counters = ["ops", "nodes", "created", "removed", "strings", "owned", "wire", "allocs", "allocated"]
output.push(["case", "action", "codec", "run", "n", ...counters, "minor_gc", "major_gc", "peak_heap_B", "disposed_heap_B",
  ...phases.map((key) => key + "_us"), "raw_json_us", "bridge_us", "bridge_p95_us", "min_group_p95_us", "max_group_p95_us"].join(","))

for (const samples of Object.values(Object.groupBy(rows, (r) => `${r.case}/${r.action}/${r.codec}/${r.run}`))) {
  const first = samples[0]
  const median = (key) => percentile(samples.map((s) => s[key]), 0.5)
  const sum = (key) => samples.reduce((total, s) => total + s[key], 0)
  const groups = Object.values(Object.groupBy(samples, (s) => s.group))
  const tails = groups.map((group) => percentile(group.map((s) => s.bridge), 0.95))
  const steady = first.action === "update"
  if (steady && (groups.length < 5 || groups.some((g) => g.length < 100))) throw new Error("Insufficient paired samples")
  output.push([first.case, first.action, first.codec, first.run, samples.length, ...counters.map(median), sum("minor"), sum("major"),
    Math.max(...samples.map((s) => s.heap)), first.after_gc ?? "", ...phases.map((key) => us(median(key))),
    us(median("raw")), us(median("bridge")), ...(steady ? [percentile(tails, 0.5), Math.min(...tails), Math.max(...tails)].map(us) : ["", "", ""])].join(","))
}
writeFileSync("build/comparison.csv", output.join("\n") + "\n")
console.log(`Compared ${rows.length} turns; raw ns in build/turns.jsonl, summary in build/comparison.csv`)
