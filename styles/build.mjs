import { Buffer } from "node:buffer"
import { readFile } from "node:fs/promises"
import { createRequire } from "node:module"
import { fileURLToPath, pathToFileURL } from "node:url"
import { lusxPlugin } from "../../../lui/packages/lusx-ts/dist/rolldown.js"

const fromLusx = createRequire(new URL("../../../lui/packages/lusx-ts/package.json", import.meta.url))
const { rolldown } = await import(pathToFileURL(fromLusx.resolve("rolldown")))
const appearance = fileURLToPath(new URL("appearance.ts", import.meta.url))
const entry = fileURLToPath(new URL("disclosure.ts", import.meta.url))
const tsconfig = fileURLToPath(new URL("../tsconfig.json", import.meta.url))

async function generate(input, output) {
  const bundle = await rolldown({
    ...input, platform: "browser", tsconfig, resolve: { conditionNames: ["production"] }
  })
  try {
    return (await bundle.generate(output)).output
  } finally {
    await bundle.close()
  }
}

function script(outputs) {
  const chunks = outputs.filter((file) => file.type === "chunk")
  if (chunks.length !== 1 || chunks[0].imports.length || chunks[0].dynamicImports.length) {
    throw new Error("Expected one standalone styles script")
  }
  return chunks[0].code
}

export async function buildStyles() {
  // Extract all rules in one pass before either variant tree-shakes the static
  // style declarations. Neither variant needs a runtime class-to-ID table.
  const stylesheet = await generate({
    input: appearance,
    plugins: [lusxPlugin({ lightningcss: false })]
  }, { format: "esm" })
  const compiledAppearance = script(stylesheet)
  const generatedCss = stylesheet.find((file) => file.type === "asset" && file.fileName === "lusx.css")
  if (typeof generatedCss?.source !== "string" || !generatedCss.source) {
    throw new Error("Lusx did not emit the fixture stylesheet")
  }
  const { resolveStaticStyles } = await import(`data:text/javascript;base64,${Buffer.from(compiledAppearance).toString("base64")}`)
  const entries = Object.entries(resolveStaticStyles())
  // These are the two mapped bindings (controls and sample rows). Singleton
  // combinations do not pay for a manifest entry.
  const repeated = new Set(["row", "button"])
  const unique = new Set()
  for (const [name, { className, vars }] of entries) {
    if (!className || vars.length !== 0) throw new Error(`Style ${name} is not a nonempty static class combination`)
    if (repeated.has(name)) unique.add(className)
  }
  const classes = [...unique].sort()
  const ids = new Map(classes.map((className, id) => [className, String(id)]))

  const bundle = async (compact) => script(await generate({
    input: entry,
    plugins: [{
      name: "compiled-fixture-appearance",
      load(id) {
        if (id === appearance) return compiledAppearance
      }
    }],
    transform: {
      define: {
        BLITZ_STYLE_OPS: "true",
        FIXTURE_STYLE_VALUES: JSON.stringify(Object.fromEntries(entries.map(([name, { className }]) => [
          name, compact && ids.has(className) ? ["blitz:style-id", ids.get(className)] : ["class", className]
        ])))
      }
    }
  }, { format: "iife", minify: true }))

  const [plain, compact, authoredCss] = await Promise.all([
    bundle(false), bundle(true), readFile(new URL("fixture.css", import.meta.url), "utf8")
  ])
  return { plain, compact, css: `${generatedCss.source}\n${authoredCss}`, classes }
}
