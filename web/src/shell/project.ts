import { CompilerClient, type CompilerStatus } from '../compiler/client'
import type { CompilerUrls, CompileResult } from '../compiler/protocol'
import { fetchFile } from '../runtime/loader'
import type { Diagnostic, Example } from '../types'

type Files = Record<string, string>

async function loadAssets(example: Example, signal: AbortSignal) {
  const assets = new Map<string, Uint8Array>()
  await Promise.all(example.privAssets?.map(async asset => {
    const response = await fetchFile(asset.url, signal)
    assets.set(asset.path, new Uint8Array(await response.arrayBuffer()))
  }) ?? [])
  return assets
}

export class Playground {
  private client: CompilerClient
  private drafts = new Map<string, { original: Files; files: Files }>()
  private request?: AbortController
  private example!: Example
  private original: Files = {}
  private assetsReady = false
  private assets?: Promise<Map<string, Uint8Array>>
  private pending?: number
  private scheduled = false
  private submitting = false
  private started = 0
  private loading = false
  revision = 0
  files: Files = {}
  private auto = true
  status = ''
  duration?: number
  diagnostics: Diagnostic[] = []
  error = ''

  constructor(urls: CompilerUrls, private replacePackage: (bytes: Uint8Array) => void,
    private render: () => void) {
    this.client = new CompilerClient(urls, {
      onResult: result => this.result(result),
      onStatus: status => this.progress(status),
    })
  }

  get projectId() { return this.example.id }
  get entry() { return `src/${this.example.entry}.gleam` }
  get dirty() {
    return Object.keys(this.original).length !== Object.keys(this.files).length ||
      Object.keys(this.original).some(path => this.original[path] !== this.files[path])
  }

  close() {
    this.client.cancelPending()
    this.request?.abort()
    this.request = undefined
    this.pending = undefined
    this.assetsReady = false
    this.assets = undefined
  }

  dispose() {
    this.close()
    this.client.dispose()
  }

  async open(example: Example) {
    this.close()
    this.example = example
    this.request = new AbortController()
    const { signal } = this.request
    let draft = this.drafts.get(example.id)
    if (!draft) {
      const original: Files = await (await fetchFile(example.source, signal)).json()
      if (signal.aborted) return
      draft = { original, files: { ...original } }
      this.drafts.set(example.id, draft)
    }
    this.original = draft.original
    this.files = draft.files
    this.changed(false)
    return true
  }

  setAuto(enabled: boolean) {
    this.auto = enabled
    if (enabled) void this.run()
    else if (this.scheduled) this.changed(false)
  }

  changed(schedule = this.auto) {
    this.revision++
    this.pending = undefined
    this.scheduled = false
    this.duration = undefined
    this.diagnostics = []
    this.error = ''
    this.status = this.dirty ? 'Edited' : 'Original source'
    if (schedule) void this.run(true)
    else this.render()
  }

  reset() {
    for (const path in this.files) delete this.files[path]
    Object.assign(this.files, this.original)
    this.changed(false)
    void this.run()
  }

  async run(debounce = false) {
    const request = this.request
    if (!request) return
    this.scheduled = debounce
    const revision = ++this.revision
    const { projectId, example, files } = this
    if (!this.assetsReady) {
      if (example.privAssets?.length) {
        this.status = 'Loading assets…'
        this.render()
      }
      this.assets ??= loadAssets(example, request.signal)
      try {
        const loaded = await this.assets
        if (request.signal.aborted || revision !== this.revision) return
        this.client.syncAssets(projectId, loaded)
      } catch (error) {
        if (request.signal.aborted || revision !== this.revision) return
        this.assets = undefined
        this.fail(String(error))
        return
      }
      this.assetsReady = true
      this.assets = undefined
    }
    this.error = ''
    this.status = this.loading ? 'Loading compiler…' : 'Queued…'
    const project = { projectId, entry: example.entry, files }
    // The client can report loading/compiling synchronously before it returns
    // the revision, or later as an earlier request drains.
    this.submitting = true
    this.pending = debounce ? this.client.scheduleCompile(project) : this.client.compileNow(project)
    this.submitting = false
    this.render()
  }

  private progress(status: CompilerStatus) {
    this.loading = status.type === 'loading' || status.type === 'restarting'
    if (!this.submitting && this.pending === undefined) return
    if (status.type === 'compiling') {
      this.started = performance.now()
      this.status = 'Compiling…'
    } else if (status.type === 'loading') this.status = 'Loading compiler…'
    else if (status.type === 'restarting') {
      this.error = status.message
      this.status = 'Restarting compiler…'
    } else if (status.type === 'failed') return this.fail(status.message)
    else return
    this.render()
  }

  private fail(message: string) {
    this.status = 'Run failed'
    this.error = message
    this.render()
  }

  private result(result: CompileResult) {
    if (result.projectId !== this.projectId || result.revision !== this.pending) return
    this.pending = undefined
    this.scheduled = false
    this.duration = Math.round(performance.now() - this.started)
    this.diagnostics = result.diagnostics
    this.error = ''
    if (result.ok) {
      try { this.replacePackage(result.bytes) } catch (error) { return this.fail(String(error)) }
      this.status = `Compiled in ${this.duration} ms`
    } else this.status = 'Compile failed'
    this.render()
  }
}
