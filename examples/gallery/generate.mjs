import { existsSync, readFileSync, writeFileSync } from "node:fs"

const source = new URL("inks.json", import.meta.url)
const ts = new URL("inks.generated.ts", import.meta.url)
const gleam = new URL("../../adapters/lui/src/gallery_inks.gleam", import.meta.url)
const header = "// Generated from examples/gallery/inks.json by examples/gallery/generate.mjs."

function writeChanged(file, text) {
  if (!existsSync(file) || readFileSync(file, "utf8") !== text) writeFileSync(file, text)
}

export function generateSamples() {
  const inks = JSON.parse(readFileSync(source, "utf8"))
  if (!Array.isArray(inks) || inks.length === 0) throw Error("Expected a non-empty palette in inks.json")
  const colors = new Set()
  for (const [index, ink] of inks.entries()) {
    if (typeof ink?.name !== "string" || !ink.name.trim() || /[\u0000-\u001F\u007F\uD800-\uDFFF]/u.test(ink.name)
      || typeof ink.hex !== "string" || !/^#[0-9A-F]{6}$/u.test(ink.hex) || colors.has(ink.hex)) {
      throw Error(`Expected an ink name and a unique uppercase #RRGGBB at inks.json entry ${index + 1}`)
    }
    colors.add(ink.hex)
  }

  const [first] = inks
  const row = ({ name, hex }) => `Ink(${JSON.stringify(name)}, ${JSON.stringify(hex)})`
  writeChanged(ts, `${header}
export type Ink = { name: string; hex: string }
export const inks: readonly Ink[] = [
${inks.map(({ name, hex }) => `  { name: ${JSON.stringify(name)}, hex: ${JSON.stringify(hex)} }`).join(",\n")}
]
`)
  writeChanged(gleam, `${header}
pub type Ink {
  Ink(name: String, hex: String)
}

pub const default_ink: Ink = ${row(first)}

pub const inks: List(Ink) = [
${inks.map((ink, index) => `  ${index === 0 ? "default_ink" : row(ink)},`).join("\n")}
]
`)
}
