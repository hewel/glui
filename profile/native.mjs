import { readFileSync, writeFileSync } from "node:fs"

const rows = ["case,codec,action,valid,sample,content_ms,input_to_commit_ms,commit_to_ready_median_ms,response_ms,presented,missed_vblanks"]
const sections = (data, name) => data.sections.find((s) => s.name === name)
for (const [scenario, count] of [["app", 30], ["app", 300], ["list", 10000]]) {
  for (const codec of ["json", "direct", "numeric", "frame"]) {
    const dir = `build/native/${scenario}/${codec}/144hz/${count}`
    const report = (step) => JSON.parse(readFileSync(`${dir}/${step}.json`, "utf8"))
    const key = `${scenario}-${count},${codec}`
    const launch = report("startup").launches[0]
    if (launch?.content_ms == null) throw Error(`Missing startup observation: ${dir}`)
    rows.push(`${key},startup,,0,${launch.content_ms},,,,,`)
    for (const step of scenario === "list" ? ["click-sort"] : ["click-sort", "key-search"]) {
      const data = report(step)
      const latency = sections(data, "latency")
      // gui-bench/plots/common.py: response_samples, not presentation minus input.
      const ready = latency.metrics.find((m) => m.name === "commit_to_ready_p50" && !m.variant)?.median ?? 0
      const samples = latency.iterations.flatMap((it) => it.report.samples)
      if (!samples.length) throw Error(`No samples: ${dir}/${step}`)
      for (const [i, sample] of samples.entries()) {
        const elapsed = sample.input_to_commit_ms
        if (sample.timed_out || elapsed == null) throw Error(`Unanswered probe: ${dir}/${step}`)
        rows.push(`${key},${step},${data.validity.valid},${i},,${elapsed},${ready},${elapsed + ready},,`)
      }
    }
    const step = count === 30 ? "scroll-wheel" : "scroll"
    const data = report(step)
    for (const [i, { report }] of sections(data, "frame_pacing").iterations.entries()) {
      if (!report.presented) throw Error(`No scroll frames: ${dir}`)
      rows.push(`${key},${step},${data.validity.valid},${i},,,,,${report.presented},${report.missed_vblanks}`)
    }
  }
}
writeFileSync("build/native.csv", rows.join("\n") + "\n")
console.log(`Recorded ${rows.length - 1} native observations in build/native.csv`)
