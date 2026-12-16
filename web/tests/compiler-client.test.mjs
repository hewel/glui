import assert from 'node:assert/strict'
import test from 'node:test'
import { CompilerClient } from '../src/compiler/client.ts'

const project = { projectId: 'demo', entry: 'main', files: { main: 'first' } }
const edited = { ...project, files: { main: 'second' } }

class FakeWorker {
  sent = []
  terminated = false

  postMessage(message) {
    if (message.type === this.throwOn) throw new Error('Cannot clone request')
    this.sent.push(structuredClone(message))
  }

  terminate() { this.terminated = true }
  ready() { this.onmessage({ data: { type: 'ready' } }) }
  fail(phase, revision) {
    this.onmessage({ data: { type: 'failure', phase, revision, message: 'trap' } })
  }

  finish(revision) {
    const request = this.sent.at(-1)
    assert.equal(request.type, 'compile')
    assert.equal(request.revision, revision)
    this.onmessage({ data: { type: 'result', revision, projectId: request.projectId,
      ok: true, bytes: new Uint8Array([1]), diagnostics: [] } })
  }
}

function setup(t) {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const workers = [], statuses = [], results = []
  const client = new CompilerClient({ js: 'js', wasm: 'wasm', dependencies: 'deps' }, {
    resolveUrl: path => path,
    createWorker() {
      const worker = new FakeWorker()
      workers.push(worker)
      return worker
    },
    onResult: result => results.push(result.revision),
    onStatus: status => statuses.push(status),
    timeoutMs: 1000,
  })
  t.after(() => client.dispose())
  return { client, workers, statuses, results }
}

test('init retry does not consume the first compile retry; recovery restores owned assets first', t => {
  const { client, workers, results } = setup(t)
  const bytes = new Uint8Array([42])
  client.syncAssets('demo', new Map([['icon', bytes]]))
  client.compileNow(project)
  workers[0].fail('init')
  workers[1].ready()
  bytes[0] = 0
  workers[1].fail('compile', 1)
  workers[2].ready()
  assert.deepEqual(workers[2].sent.map(m => m.type), ['init', 'assets', 'compile'])
  assert.deepEqual(workers[2].sent[1].set.get('icon'), new Uint8Array([42]))
  workers[2].finish(1)
  assert.deepEqual(results, [1])
})

test('two consecutive init failures stop until an explicit edit resets the budget', t => {
  const { client, workers, statuses, results } = setup(t)
  client.compileNow(project)
  workers[0].fail('init')
  workers[1].fail('init')
  t.mock.timers.tick(5000)
  assert.equal(workers.length, 2)
  assert.equal(statuses.at(-1).type, 'failed')
  assert.equal(statuses.at(-1).phase, 'init')
  client.compileNow(edited)
  workers[2].fail('init')
  workers[3].ready()
  workers[3].finish(2)
  assert.deepEqual(results, [2])
})

for (const failure of ['failure', 'crash', 'timeout']) {
  test(`a ${failure} on the retry preserves the newer edit and its retry budget`, t => {
    const { client, workers, statuses, results } = setup(t)
    client.compileNow(project)
    workers[0].ready()
    workers[0].fail('compile', 1)
    workers[1].ready()
    assert.equal(workers[1].sent.at(-1).revision, 1)
    client.scheduleCompile(edited)
    if (failure === 'timeout') t.mock.timers.tick(1000)
    else if (failure === 'crash') workers[1].onerror({ message: 'crash', preventDefault() {} })
    else workers[1].fail('compile', 1)
    assert.ok(workers[1].terminated)
    workers[2].ready()
    assert.deepEqual(workers[2].sent.at(-1), { ...edited, type: 'compile', revision: 2 })
    workers[2].fail('compile', 2)
    workers[3].ready()
    workers[3].finish(2)
    assert.deepEqual(results, [2])
    assert.ok(!statuses.some(s => s.type === 'failed'))
  })
}

test('a second failure is terminal only for that revision', t => {
  const { client, workers, statuses, results } = setup(t)
  client.compileNow(project)
  for (let i = 0; i < 2; i++) {
    workers[i].ready()
    workers[i].fail('compile', 1)
  }
  assert.equal(workers.length, 2)
  assert.deepEqual(statuses.at(-1), { type: 'failed', phase: 'compile', revision: 1, message: 'trap' })
  client.compileNow(edited)
  workers[2].ready()
  workers[2].finish(2)
  assert.deepEqual(results, [2])
})

for (const failure of ['messageerror', 'postMessage']) {
  test(`${failure} recovers immediately without waiting for the watchdog`, t => {
    const { client, workers, statuses, results } = setup(t)
    client.compileNow(project)
    if (failure === 'postMessage') workers[0].throwOn = 'compile'
    workers[0].ready()
    if (failure === 'messageerror') workers[0].onmessageerror({})
    assert.ok(workers[0].terminated)
    const restart = statuses.find(s => s.type === 'restarting')
    assert.equal(restart.phase, 'compile')
    assert.equal(restart.revision, 1)
    assert.equal(statuses.at(-1).type, 'loading')
    workers[1].ready()
    workers[1].finish(1)
    t.mock.timers.tick(5000)
    assert.equal(workers.length, 2)
    assert.deepEqual(results, [1])
  })
}

test('repeated asset post failures stop without dispatching source or reporting ready', t => {
  const { client, workers, statuses } = setup(t)
  client.syncAssets('demo', new Map([['icon', new Uint8Array([1])]]))
  client.compileNow(project)
  for (let i = 0; i < 2; i++) {
    workers[i].throwOn = 'assets'
    workers[i].ready()
    assert.deepEqual(workers[i].sent.map(m => m.type), ['init'])
  }
  assert.equal(workers.length, 2)
  assert.equal(statuses.at(-1).type, 'failed')
  assert.equal(statuses.at(-1).phase, 'assets')
})

test('worker reports the failing compile revision and readable diagnostics', async t => {
  const messages = []
  globalThis.self = { postMessage: message => messages.push(message), close() {} }
  t.after(() => { delete globalThis.self })
  await import('../src/compiler/compiler.worker.ts')
  const binding = `
    export default function init() {}
    export class GluiCompiler {
      compile() {
        throw [{ title: 'Parse', message: 'Missing expression' }, { title: 'Type', message: 'Unknown name' }]
      }
    }`
  const urls = { js: `data:text/javascript,${encodeURIComponent(binding)}`, dependencies: 'data:application/json,{}' }
  await self.onmessage({ data: { type: 'init', urls } })
  await self.onmessage({ data: { ...project, type: 'compile', revision: 7 } })
  assert.deepEqual(messages.at(-1), {
    type: 'failure', phase: 'compile', revision: 7, message: 'Parse: Missing expression\nType: Unknown name',
  })
})

test('cancelPending drops debounced and queued work and ignores a sole active result', t => {
  const { client, workers, results } = setup(t)
  client.scheduleCompile(project)
  client.cancelPending()
  t.mock.timers.tick(300)
  assert.equal(workers.length, 0)
  const revision = client.compileNow(project)
  const worker = workers[0]
  worker.ready()
  client.cancelPending('demo')
  worker.finish(revision)
  assert.deepEqual(results, [])
  const next = client.compileNow(project)
  client.scheduleCompile(edited)
  client.cancelPending()
  worker.finish(next)
  assert.equal(worker.sent.at(-1).revision, next)
  assert.deepEqual(results, [])
  const live = client.scheduleCompile(edited)
  client.cancelPending('other')
  t.mock.timers.tick(300)
  worker.finish(live)
  assert.deepEqual(results, [live])
})
