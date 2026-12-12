const samples = (await Bun.file("build/frontends.jsonl").text()).trim().split("\n").map(JSON.parse)
const groups = new Map()
for (const sample of samples) {
  const frontend = sample.bundle === "dashboard" ? "effect" : sample.bundle.slice("dashboard-".length)
  const key = `${sample.case},${sample.action},${frontend}`
  if (!groups.has(key)) groups.set(key, [])
  groups.get(key).push(sample)
}

function median(values) {
  values.sort((a, b) => a - b)
  const mid = values.length >> 1
  return (values[mid] + values[(values.length - 1) >> 1]) / 2
}

const columns = ["cold", "js", "bridge", "replay", "layout", "paint", "total"]
const csv = [["case", "action", "frontend", "n", ...columns.map((key) => key + "_ms"), "cold_plus_total_ms",
  "ops", "created", "removed", "nodes", "heap_MiB", "minor", "major", "app_js_B", "app_ibc_B"].join(",")]
for (const [key, rows] of groups) {
  const ms = (f) => (median(rows.map(f)) / 1e6).toFixed(3)
  const field = (name) => median(rows.map((r) => r[name]))
  csv.push([key, rows.length, ...columns.map((name) => ms((r) => r[name])), ms((r) => r.cold + r.total),
    ...["ops", "created", "removed", "nodes"].map(field), (field("heap") / 1048576).toFixed(2),
    field("minor"), field("major"), field("app_js_B"), field("app_ibc_B")].join(","))
}
const report = csv.join("\n") + "\n"
await Bun.write("build/frontends.csv", report)
process.stdout.write(report)
