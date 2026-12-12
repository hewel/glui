import { createHash } from "node:crypto"
import { readFileSync, writeFileSync } from "node:fs"

const source = readFileSync(new URL("protocol.json", import.meta.url), "utf8")
const { version, operations, tags, attributes, maxOps } = JSON.parse(source)
const digest = createHash("sha256").update(source).digest("hex")
export { version, digest }
const constant = (name) => name.replace(/[A-Z]/g, (c) => "_" + c).toUpperCase()
const types = {
  id: ["number", "read_id(&tuple, #)?"],
  "id?": ["number | null", "read_anchor(&tuple, #)?"],
  u32: ["number", "read_u32(&tuple, #)?"],
  name: ["string", "self.read_name(&mut tuple, #)?"],
  tag: ["number | string", "self.numeric_name(&mut tuple, #, &*TAGS)?"],
  attr: ["number | string", "self.numeric_name(&mut tuple, #, &*ATTRIBUTES)?"],
  string: ["string", "self.read_string(&mut tuple, #, MAX_STRING_BYTES)?"],
  "string?": ["string | null", "self.optional_string(&mut tuple, #)?"]
}
const entries = Object.entries(operations)
const arity = entries.map(([, fields]) => fields.length + 1)
const js = [`export const VERSION = ${version}, MAX_OPS = ${maxOps}`, `export const ARITY = [${arity}] as const`]
const rs = [
  "use super::*; use std::sync::LazyLock; use blitz_dom::LocalName;",
  `pub(crate) const VERSION: u32 = ${version};`,
  `pub(crate) const DIGEST: &str = "${digest}";`,
  `const _: () = assert!(MAX_OPS == ${maxOps});`,
  `pub(crate) const ARITY: &[usize] = &[${arity}];`,
  `pub(crate) const MIN_ARITY: usize = ${Math.min(...arity)};`,
  `pub(crate) const MAX_ARITY: usize = ${Math.max(...arity)};`,
  "const _: () = assert!(MAX_FIELDS == MAX_ARITY);"
]
const tuples = [], arms = []
for (const [opcode, [name, fields]] of entries.entries()) {
  const key = constant(name)
  js.push(`export const ${key} = ${opcode}`)
  rs.push(`pub(crate) const ${key}: u32 = ${opcode};`)
  tuples.push(`[typeof ${key}, ${fields.map((f) => types[f][0]).join(", ")}]`)
  const variant = name === "el" ? "Element" : name[0].toUpperCase() + name.slice(1)
  arms.push(`${key} => Op::${variant}(${fields.map((f, i) => types[f][1].replace("#", i + 1)).join(", ")}),`)
}
js.push(`export type NumericOp = ${tuples.join(" | ")}`)
for (const [fn, table, values] of [["tagId", "TAGS", tags], ["attrId", "ATTRIBUTES", attributes]]) {
  if (new Set(values).size !== values.length || !values.every((v) => /^[a-z][a-z0-9-]*$/.test(v))) throw Error(`Invalid ${table}`)
  js.push(`export function ${fn}(name: string): number | string { switch (name) {`,
    ...values.map((v, i) => `case "${v}": return ${i}`), "default: return name } }")
  rs.push(`pub(crate) static ${table}: LazyLock<[LocalName; ${values.length}]> = LazyLock::new(|| [${values.map((v) => `LocalName::from("${v}")`)}]);`)
}
rs.push(`impl<'a> Batch<'a> {
    pub(super) fn numeric(&mut self, mut tuple: impl Tuple<'a>) -> Result<Op<'a>> {
        ensure!(tuple.len() != 0, "missing opcode");
        let code = read_id(&tuple, 0).context("expected numeric opcode")?;
        let arity = ARITY.get(code as usize).context("unknown opcode")?;
        ensure!(tuple.len() == *arity, "wrong tuple length (expected {arity})");
        Ok(match code { ${arms.join("\n")} _ => unreachable!() })
    }
}`)

export function generate(outdir) {
  writeFileSync(outdir + "schema.ts", js.join("\n") + "\n")
  writeFileSync(outdir + "schema.rs", rs.join("\n") + "\n")
}

// Length prefixes make the JS/CSS/manifest boundary part of the digest.
export function artifactHash(codec, script, css, classes) {
  const hash = createHash("sha256")
  for (const part of [String(version), digest, codec, script, css, ...classes]) {
    hash.update(`${Buffer.byteLength(part)}:`).update(part)
  }
  return hash.digest("hex")
}
