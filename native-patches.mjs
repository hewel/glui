import { createHash } from "node:crypto"
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs"
import { homedir } from "node:os"
import { join } from "node:path"
import { fileURLToPath } from "node:url"

// Match the published archives formerly pinned in Cargo.lock, including their
// normalized manifests. The generated source trees are disposable build output.
const version = "0.3.0-beta.7"
const packages = {
  "blitz-dom": {
    checksum: "6ea79505496cf8419bf0e6709dbc7fc6a937d8740f432bb0f6f861e09cda4182",
    patches: [
      "upstream/1919-device-pixel-rounding",
      "upstream/1651-scroll-client-rect",
      "upstream/1815-placeholder-dom",
      "upstream/1519-value-caret",
      "local/controlled-input",
      "local/placeholder-shown",
      "local/ime-composition",
    ],
  },
  "blitz-paint": {
    checksum: "3e2899b9d1f52a9e96654b14b81a7ccef6cd8ba7a7d2b1e878ca1d8ca5bcb324",
    patches: ["upstream/1815-placeholder-paint", "local/placeholder-paint"],
  },
}
const root = fileURLToPath(new URL("./", import.meta.url))
const output = join(root, "build", "native-patches")
const cargoCache = join(process.env.CARGO_HOME ?? join(homedir(), ".cargo"), "registry", "cache")
const sha256 = data => createHash("sha256").update(data).digest("hex")

async function readArchive(name, archive) {
  if (existsSync(cargoCache)) {
    for (const registry of readdirSync(cargoCache)) {
      const path = join(cargoCache, registry, archive)
      if (existsSync(path)) return readFileSync(path)
    }
  }
  const response = await fetch(`https://static.crates.io/crates/${name}/${archive}`)
  if (!response.ok) throw Error(`Could not download ${archive}: HTTP ${response.status}`)
  return new Uint8Array(await response.arrayBuffer())
}

function run(command, cwd, stdin) {
  const result = Bun.spawnSync(command, { cwd, stdin, stdout: "inherit", stderr: "inherit" })
  if (!result.success) throw Error(`${command[0]} failed in ${cwd} (exit ${result.exitCode})`)
}

export async function prepareNativePatches() {
  for (const [name, { checksum, patches }] of Object.entries(packages)) {
    const stem = `${name}-${version}`
    const dest = join(output, stem)
    const series = patches.map(path => readFileSync(join(root, "native-patches", `${path}.patch`)))
    const stamp = [checksum, ...series.map(sha256)].join(" ") + "\n"
    const stampPath = join(dest, ".ibex-blitz-patch")
    if (existsSync(stampPath) && readFileSync(stampPath, "utf8") === stamp) continue

    const archive = `${stem}.crate`
    const bytes = await readArchive(name, archive)
    if (sha256(bytes) !== checksum) throw Error(`Checksum mismatch for ${archive}`)

    mkdirSync(output, { recursive: true })
    const tmp = mkdtempSync(join(output, `${stem}.`))
    try {
      run(["tar", "-xzf", "-", "--strip-components=1"], tmp, bytes)
      for (const patch of series) {
        run(["patch", "-p1", "-F", "0", "-t", "-N"], tmp, patch)
      }
      writeFileSync(join(tmp, ".ibex-blitz-patch"), stamp)
      rmSync(dest, { recursive: true, force: true })
      renameSync(tmp, dest)
    } finally {
      rmSync(tmp, { recursive: true, force: true })
    }
  }
}

if (import.meta.main) await prepareNativePatches()
