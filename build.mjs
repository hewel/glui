import { fileURLToPath } from "node:url"
import { mkdirSync, readFileSync, writeFileSync } from "node:fs"
import { basename, resolve } from "node:path"
import { parseArgs } from "node:util"
import { artifactHash, digest as protocolDigest, generate, version } from "./schema.mjs"
import { generateSamples } from "./examples/gallery/generate.mjs"
import { prepareNativePatches } from "./native-patches.mjs"

const root = fileURLToPath(new URL("./", import.meta.url))
const outdir = root + "build/"
const { values: options } = parseArgs({ options: {
  profile: { type: "boolean" }, frontends: { type: "boolean" },
  frontend: { type: "string" }, gallery: { type: "string" }, entry: { type: "string" }
} })
if (Object.keys(options).length > 1) throw Error("Choose one of --profile, --frontends, --frontend NAME, --gallery NAME or --entry FILE")
const profile = options.frontends || options.profile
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

const counters = new Map([
  ["effect", "app.ts"],
  ["solid", "examples/solid.ts"],
  ["lui", "adapters/lui/src/counter.gleam"],
  ["react", "examples/react.js"]
])
const galleries = new Map([
  ["effect", "examples/gallery/effect.ts"],
  ["solid", "examples/gallery/solid.ts"],
  ["lui", "adapters/lui/src/gallery.gleam"],
  ["react", "examples/gallery/react.js"]
])

function prepare(cmd, cwd = root) {
  const result = Bun.spawnSync(cmd, { cwd, stdout: "inherit", stderr: "inherit" })
  if (!result.success) throw Error(`${cmd.join(" ")} failed in ${cwd}`)
}

function installFrontends() {
  prepare(["bun", "install", "--frozen-lockfile", "--ignore-scripts"])
}

// The JS bridge and the application must use the same Gleam dependency graph.
// Load main() from the caller's package, without a JS entry file per program.
function compileGleam(file) {
  const split = file.lastIndexOf("/src/")
  if (split < 0) throw Error("Gleam entries must be under the package's src/ directory")
  const cwd = file.slice(0, split)
  const { name } = Bun.TOML.parse(readFileSync(`${cwd}/gleam.toml`, "utf8"))
  prepare(["gleam", "build", "--target", "javascript"], cwd)
  const module = file.slice(split + 5, -".gleam".length)
  return `${cwd}/build/dev/javascript/${name}/${module}.mjs`
}

const native = {
  name: "native-application",
  setup(build) {
    build.onResolve({ filter: /^ibex-blitz:host$/ }, () => ({ path: root + "host/index.ts" }))
    build.onResolve({ filter: /^ibex-blitz:ui-sdk$/ }, () => ({ path: root + "adapters/ui-sdk.ts" }))
    build.onResolve({ filter: /^ibex-blitz:gallery$/ }, () => ({ path: root + "examples/gallery/showcase.ts" }))
    build.onResolve({ filter: /^ibex-blitz:appearance$/ }, () => ({ path: root + "examples/gallery/appearance.ts" }))
    build.onLoad({ filter: /\/examples\/gallery\/appearance\.ts$/ }, async ({ path }) => {
      const { compileAppearance } = await import("./styles/build.mjs")
      const { code, css } = await compileAppearance(path)
      writeFileSync(outdir + "gallery.lusx.css", css)
      return { contents: code, loader: "js" }
    })
    build.onLoad({ filter: /\.gleam$/ }, ({ path }) => ({
      contents: `import { main } from ${JSON.stringify(compileGleam(path))}; main()`, loader: "js"
    }))
  }
}

async function bundle(entries, codec = "Direct", edition = "", probe) {
  const result = await Bun.build({
    entrypoints: entries.map((path) => resolve(root, path)),
    naming: "[name].[ext]",
    format: "iife",
    target: "browser",
    conditions: ["production", "browser"],
    minify: true,
    define: {
      BLITZ_STYLE_OPS: "false",
      EFFECT_BENCH_TUNED: String(edition !== "plain"),
      "process.env.NODE_ENV": '"production"'
    },
    plugins: probe ? [probe] : codec === "Direct" ? [native] : [{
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
  return result.outputs
}

async function benchmarks(codec, edition = "", probe) {
  const entries = edition ? ["profile/dashboard.ts"] : ["app.ts", "profile/dashboard.ts", "profile/workload.js"]
  const suffix = edition ? `-${edition}` : codec === "Direct" ? "" : `-${codec.toLowerCase()}`
  for (const output of await bundle(entries, codec, edition, probe)) {
    const name = basename(output.path, ".js")
    const script = await output.text()
    if (name === "app" && codec === "Direct") {
      writeFileSync(outdir + "app.js", script)
      register("app-direct", codec, script)
    } else register(name + suffix, codec, script)
  }
}

await prepareNativePatches()
generateSamples()
generate(outdir)
if (!profile) {
  const choices = options.gallery === undefined ? counters : galleries
  const frontend = options.gallery ?? options.frontend ?? "effect"
  const entry = options.entry ?? choices.get(frontend)
  if (!entry) throw Error(`Expected a frontend: ${[...choices.keys()].join(", ")}`)
  if (options.gallery || options.entry || frontend === "solid" || frontend === "react") installFrontends()
  const [output] = await bundle([entry])
  const name = options.gallery ? `gallery-${frontend}` : options.entry ? "entry" : options.frontend ? `counter-${frontend}` : "app"
  writeFileSync(`${outdir}${name}.js`, await output.text())
  console.log(`Built ${name}.js (${output.size} bytes)`)
} else {
  await benchmarks("Direct")
  await benchmarks("Numeric")
  await benchmarks("Frame")
  const { phaseProbe } = await import("./profile/probe.mjs")
  await benchmarks("Direct", "plain")
  for (const name of ["phases", "host"]) await benchmarks("Direct", name, phaseProbe(name))
  const { buildStyles } = await import("./styles/build.mjs")
  const { plain, compact, css, classes } = await buildStyles()
  writeFileSync(outdir + "disclosure.css", css)
  register("disclosure", "Plain", plain, css)
  register("disclosure-compact", "Compact", compact, css, classes)
  writeFileSync(outdir + "artifacts.rs", `(${version}, "${protocolDigest}", [${artifacts.join(",\n")}])\n`)
}

if (options.frontends) {
  installFrontends()
  prepare(["gleam", "build", "--target", "javascript"], root + "adapters/lui")
  artifacts.length = 0
  const entries = ["lui", "solid", "react"].map((name) => `profile/frontends/${name}.js`)
  for (const output of await bundle(entries)) {
    register(`dashboard-${basename(output.path, ".js")}`, "Direct", await output.text())
  }
  writeFileSync(outdir + "frontends.rs", `[${artifacts.join(",\n")}]\n`)
}
