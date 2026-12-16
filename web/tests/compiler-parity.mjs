// Run after scripts/build-web.sh. Exercise the exact assets shipped to browsers.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { crc32 } from 'node:zlib'

const read = path => readFile(new URL(`../dist/${path}`, import.meta.url))
const manifest = JSON.parse(await read('manifest.json'))
assert.ok(manifest.compiler, 'Build with GLUI_WEB_COMPILER=1')
const { js, wasm, dependencies } = manifest.compiler
const binding = await import(new URL(`../dist/${js}`, import.meta.url))
const { memory } = await binding.default({ module_or_path: await read(wasm) })
const compiler = new binding.GluiCompiler(JSON.parse(await read(dependencies)))

async function example(id) {
  const { entry, source } = manifest.examples.find(item => item.id === id)
  return success(JSON.parse(await read(source)), entry)
}

function success(files, entry = 'main') {
  const { ok, diagnostics, bytes } = compiler.compile(entry, files)
  assert.ok(ok, JSON.stringify(diagnostics))
  assert.ok(bytes instanceof Uint8Array)
  const data = Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength)
  assert.equal(data.toString('ascii', 0, 5), 'GLUI\x08')
  assert.equal(data.readUInt32LE(5), crc32(data.subarray(9)))
  return bytes
}

function failure(files, phase, path) {
  const result = compiler.compile('main', files)
  assert.equal(result.ok, false, `expected ${phase} failure`)
  assert.equal(result.bytes, undefined)
  const error = result.diagnostics.find(d => d.severity === 'error' && d.phase === phase && (!path || d.path === path))
  assert.ok(error, JSON.stringify(result.diagnostics))
  return error
}

// GLUI v8: skip the header and CRC, then decode the bincode prefix through the asset map.
function decodeAssets(bytes) {
  const data = Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength)
  let offset = 9
  function length() {
    const tag = data.readUInt8(offset++)
    if (tag < 251) return tag
    assert.ok(tag <= 252, 'length exceeds package limit')
    const size = tag === 251 ? 2 : 4
    const value = data.readUIntLE(offset, size)
    offset += size
    return value
  }
  function blob() {
    const size = length()
    offset += size
    assert.ok(offset <= data.length)
    return data.subarray(offset - size, offset)
  }
  blob() // namespace
  for (let i = 0; i < 4; i++) { // permissions, model fields, messages, effects
    for (let n = length(); n; n--) blob()
  }
  blob() // view
  const assets = new Map()
  for (let n = length(); n; n--) assets.set(blob().toString(), blob())
  return assets
}

// 01–03: actual catalog sources and a higher-order stdlib call.
await example('counter')
const app = `import glui
pub fn init() { 0 }
pub fn update(model: Int, _msg: Int) { model }
pub fn view(_model: Int) { glui.column([glui.text("ready")]) }`
const main = 'src/main.gleam'
success({ [main]: 'import gleam/list\n' + app.replace('{ 0 }', '{ list.map([1, 2], fn(x) { x + 1 }) |> list.length }') })
await example('showcase')
await example('data')

// 04–07: one dependency snapshot must not cache stale user modules or failures.
const model = 'src/model.gleam'
const files = {
  [main]: `import model
import update
import view
pub fn init() { model.initial() }
pub fn update(value: Int, msg: Int) { update.apply(value, msg) }
pub fn view(value: Int) { view.render(value) }`,
  [model]: 'pub fn initial() -> Int { 41 }',
  'src/update.gleam': 'pub fn apply(value: Int, msg: Int) { value + msg }',
  'src/view.gleam': 'import glui\nimport gleam/int\npub fn render(value: Int) { glui.column([glui.text(int.to_string(value))]) }',
}
const before = success(files)
const cross = failure({ ...files, [model]: 'pub fn initial() -> Int {\n  missing\n}' }, 'type', model)
assert.equal(cross.span.startLine, 1)
assert.equal(cross.span.startColumnUtf16, 2)
files[model] = 'pub fn initial() -> Int { 42 }'
const after = success(files)
assert.notDeepEqual(before.subarray(9), after.subarray(9))
const { [model]: restored, ...deleted } = files
failure(deleted, 'type', main)
assert.deepEqual(success({ ...deleted, [model]: restored }), after)

// 08: read back the actual length-delimited resource, not a substring match.
const path = 'assets/tidal-chart.svg'
const { privAssets } = manifest.examples.find(item => item.id === 'showcase')
for (const asset of privAssets) compiler.set_asset(asset.path, await read(asset.url))
const original = decodeAssets(await example('showcase'))
const replacement = Buffer.from('<svg/>')
assert.ok(original.has(path))
assert.notDeepEqual(original.get(path), replacement)
compiler.set_asset(path, replacement)
original.set(path, replacement)
assert.deepEqual(decodeAssets(await example('showcase')), original)
compiler.clear_assets()

// 09: validation failures are diagnostics, not traps.
failure({ [main]: app, '../evil.gleam': '' }, 'parse')
compiler.set_asset('../secret.png', new Uint8Array([1]))
failure({ [main]: app }, 'bundle')
compiler.remove_asset('../secret.png')
failure({ [main]: `${app}\npub const permissions = ["bogus"]` }, 'lower', main)

// 10: exercise the release build's 8 MiB WASM stack.
const nested = 'glui.column(['.repeat(48) + 'glui.text("deep")' + '])'.repeat(48)
success({ [main]: app.replace('glui.column([glui.text("ready")])', nested) })

// 11: JS offsets count UTF-16 code units; the wire byte offsets count UTF-8.
for (const [phase, line, token] of [
  ['parse', 'pub fn bad() { #("中文\u{1f600}", ] }', ']'],
  ['type', 'pub fn bad() { #("中文\u{1f600}", missing) }', 'missing'],
  ['lower', 'pub const label = "中文\u{1f600}" pub const permissions = ["bogus"]', '"bogus"'],
]) {
  const source = `${app}\n${line}\n`.replaceAll('\n', '\r\n')
  const { span } = failure({ [main]: source }, phase, main)
  assert.equal(span.startLine, app.split('\n').length, phase)
  assert.equal(span.startColumnUtf16, line.indexOf(token), phase)
  assert.equal(span.startByte, Buffer.byteLength(source.slice(0, source.indexOf(line) + line.indexOf(token))), phase)
  const clean = compiler.compile('main', { [main]: app })
  assert.ok(clean.ok)
  assert.deepEqual(clean.diagnostics, [])
}

// 12: transfer ownership repeatedly, retaining an independent baseline.
const baseline = success({ [main]: app })
for (let i = 0; i < 12; i++) {
  const bytes = success({ [main]: app })
  assert.notEqual(bytes.buffer, memory.buffer)
  assert.notEqual(bytes.buffer, baseline.buffer)
  const transferred = structuredClone(bytes, { transfer: [bytes.buffer] })
  assert.equal(bytes.byteLength, 0)
  assert.deepEqual(transferred, baseline)
}
compiler.free()
console.log('WASM compiler parity: 12/12 passed')
