import { fileURLToPath } from "node:url"

const entries = ["app.ts"]
if (process.argv[2] === "--profile") entries.push("profile/dashboard.ts")
const outdir = fileURLToPath(new URL("build/", import.meta.url))

const result = await Bun.build({
  entrypoints: entries.map((path) => fileURLToPath(new URL(path, import.meta.url))),
  naming: "[name].[ext]",
  outdir,
  format: "iife",
  target: "browser", // Bundle a plain script without Node or Bun runtime imports.
  conditions: ["production"],
  minify: true
})

for (const bundle of result.outputs) console.log(`Built ${bundle.path} (${bundle.size} bytes)`)
