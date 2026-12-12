import { fileURLToPath } from "node:url"

const app = fileURLToPath(new URL("app.ts", import.meta.url))
const outdir = fileURLToPath(new URL("build/", import.meta.url))

const result = await Bun.build({
  entrypoints: [app],
  outdir,
  format: "iife",
  target: "browser", // Bundle a plain script without Node or Bun runtime imports.
  conditions: ["production"],
  minify: true
})

const [bundle] = result.outputs
console.log(`Built ${bundle.path} (${bundle.size} bytes)`)
