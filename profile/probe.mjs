import { readFile } from "node:fs/promises"
import { fileURLToPath } from "node:url"

const helper = JSON.stringify(fileURLToPath(new URL("./probe.js", import.meta.url)))

// Transform only the two diagnostic builds, never the sibling worktrees. Fail on
// source drift rather than silently reporting a missing measurement as zero.
function replace(source, pattern, transform) {
  const matches = [...source.matchAll(pattern)]
  if (matches.length !== 1) throw Error(`Expected one phase boundary for ${pattern}, found ${matches.length}`)
  return source.replace(pattern, transform)
}

function kernel(source, detailed) {
  // Probe component boundaries, not recursive calls to patch, patchList or create.
  for (const [name, expression] of [
    ["update", /inst\.component\.update\(\s*inst\.model,[^)]*\)/g],
    ["view", /draw\(inst, inst\.component, inst\)/g],
    ["patch", /create\(by, tree\)/g],
    ["patch", /patch\(by, inst\.rendered!, tree\)/g],
    ["patch", /place\(host, container, instance\.rendered!, null\)/g]
  ]) {
    source = replace(source, expression, (code) => `measurePhase("${name}", () => ${code})`)
  }
  source = replace(source, /close\(instance\)\s+unplace\(host, container, instance\.rendered!\)/g,
    (code) => `measurePhase("patch", () => { ${code} })`)
  if (detailed) {
    source = replace(source, /const tree = measurePhase\("view",/g,
      (code) => `probeStats.views.push(inst.component.definition.name); ${code}`)
    source = replace(source, /const layers = view\.owned\?\.length \? view\.owned : prev\.owned/g,
      (code) => `probeStats.elements++; ${code}`)
  }
  return source
}

function orders(source, detailed) {
  if (detailed) {
    source = replace(source, /const status = statuses\[item\.status\]!/g, (code) => `probeStats.built++; ${code}`)
  }
  // Orders filters/sorts inside view; OrderList sorts inside update.
  source = replace(source, /const query = h\.props\.query\.toLowerCase\(\)[\s\S]*?if \(sorted\) passing\.sort\([^\n]+/g,
    (code) => `const passing = measurePhase("data", () => { ${code}\nreturn passing })`)
  source = replace(source, /byAmount\(count\)/g, (code) => `measurePhase("data", () => ${code})`)
  return replace(source, /passing\.map\(\(item\) => [^\n]+/g,
    (code) => `measurePhase("rows", () => ${code})`)
}

export function phaseProbe(name) {
  const detailed = name === "host"
  return {
    name,
    setup(build) {
      function instrument(filter, transform) {
        build.onLoad({ filter }, async ({ path }) => ({
          loader: "ts",
          contents: `import { measurePhase, stats as probeStats, timeHost } from ${helper}\n` +
            transform(await readFile(path, "utf8"))
        }))
      }
      instrument(/\/packages\/ui\/src\/internal\/kernel\.ts$/, (source) => kernel(source, detailed))
      instrument(/\/effect-shared\/orders\.ts$/, (source) => orders(source, detailed))
      if (detailed) {
        instrument(/\/adapters\/effect\.ts$/, (source) => replace(source, /Renderer\.layer\(host\)/g,
          () => "Renderer.layer(timeHost(host))"))
      }
    }
  }
}
