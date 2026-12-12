import { fileURLToPath } from "node:url"
import { mkdirSync, writeFileSync } from "node:fs"
import { artifactHash, digest as protocolDigest, generate, version } from "./schema.mjs"

const root = fileURLToPath(new URL("./", import.meta.url))
const outdir = root + "build/"
const profile = process.argv[2] === "--profile"
mkdirSync(outdir, { recursive: true })
const artifacts = []

function register(name, codec, script, css = "", classes = []) {
  const digest = artifactHash(codec, script, css, classes)
  const styles = css ? 'include_str!("disclosure.css")' : '""'
  artifacts.push(`Input {
    name: "${name}", codec: "${codec}", script: include_str!("${name}.js"), css: ${styles},
    classes: &${JSON.stringify(classes)}, digest: "${digest}",
}`)
  writeFileSync(`${outdir}${name}.js`, script)
  console.log(`Built ${name}.js (${Buffer.byteLength(script)} bytes)`)
}

async function bundle(codec, edition = "", probe) {
  const entries = edition ? ["profile/dashboard.ts"] : profile ? ["app.ts", "profile/dashboard.ts", "profile/workload.js"] : ["app.ts"]
  const result = await Bun.build({
    entrypoints: entries.map((path) => root + path),
    naming: "[name].[ext]",
    format: "iife",
    target: "browser",
    conditions: ["production"],
    minify: true,
    define: { BLITZ_STYLE_OPS: "false", EFFECT_BENCH_TUNED: String(edition !== "plain") },
    plugins: probe ? [probe] : codec === "Direct" ? [] : [{
      name: "select-encoder",
      setup(build) {
        build.onResolve({ filter: /\/encoder\.ts$/ }, () => ({ path: "encoder", namespace: "candidate" }))
        build.onLoad({ filter: /.*/, namespace: "candidate" }, () => ({
          contents: codec === "Frame" ? `export { frameEncoder as encoder } from "${root}frame.ts"` : `export { encoder } from "${root}numeric.ts"`,
          loader: "ts"
        }))
      }
    }]
  })
  if (!result.success) throw new AggregateError(result.logs, "Bundle failed")
  for (const output of result.outputs) {
    const name = output.path.split("/").pop().slice(0, -3)
    const suffix = edition ? `-${edition}` : codec === "Direct" ? "" : `-${codec.toLowerCase()}`
    const script = await output.text()
    if (name === "app" && codec === "Direct" && profile) {
      writeFileSync(outdir + "app.js", script)
      register("app-direct", codec, script)
    } else register(name + suffix, codec, script)
  }
}

generate(outdir)
await bundle("Direct")
if (profile) {
  await bundle("Numeric")
  await bundle("Frame")
  const { phaseProbe } = await import("./profile/probe.mjs")
  await bundle("Direct", "plain")
  for (const name of ["phases", "host"]) await bundle("Direct", name, phaseProbe(name))
  const { buildStyles } = await import("./styles/build.mjs")
  const { plain, compact, css, classes } = await buildStyles()
  writeFileSync(outdir + "disclosure.css", css)
  register("disclosure", "Plain", plain, css)
  register("disclosure-compact", "Compact", compact, css, classes)
  writeFileSync(outdir + "artifacts.rs", `(${version}, "${protocolDigest}", [${artifacts.join(",\n")}])\n`)
}
