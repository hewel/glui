import type {
  CompileRequest, CompileResult, CompilerUrls, FailurePhase, Project, WorkerRequest, WorkerResponse,
} from './protocol'

export type CompilerStatus =
  | { type: 'loading' | 'ready' | 'compiling' }
  | { type: 'restarting' | 'failed'; phase: FailurePhase; revision?: number; message: string }

interface Options {
  onResult(result: CompileResult): void
  onStatus?(status: CompilerStatus): void
  timeoutMs?: number
  createWorker?(): Worker
  resolveUrl?(path: string): string
}

export class CompilerClient {
  private worker?: Worker
  private ready = false
  private disposed = false
  private initRetried = false
  private assetsRetried = false
  private retriedRevision?: number
  private revision = 0
  private active?: CompileRequest
  private pending?: CompileRequest
  private debounce?: number
  private watchdog?: number
  private projectId?: string
  private assets = new Map<string, Uint8Array>()

  private readonly urls: CompilerUrls
  private readonly options: Options

  constructor(urls: CompilerUrls, options: Options) {
    this.urls = urls
    this.options = options
  }

  cancelPending(projectId?: string) {
    if (projectId === undefined || this.pending?.projectId === projectId) {
      globalThis.clearTimeout(this.debounce)
      this.pending = undefined
    }
    if (this.active?.revision === this.revision &&
        (projectId === undefined || this.active.projectId === projectId)) this.revision++
  }

  /** Supply the complete priv/ map. Keep owned copies for recovery, even if callers edit in place. */
  syncAssets(projectId: string, assets: ReadonlyMap<string, Uint8Array>) {
    if (this.disposed) return
    const clear = projectId !== this.projectId
    if (clear) {
      this.projectId = projectId
      this.assets.clear()
      this.cancelPending()
    }
    const remove: string[] = []
    for (const path of this.assets.keys()) {
      if (!assets.has(path)) {
        remove.push(path)
        this.assets.delete(path)
      }
    }
    const set = new Map<string, Uint8Array>()
    for (const [path, bytes] of assets) {
      const old = this.assets.get(path)
      if (old?.length === bytes.length && old.every((byte, i) => byte === bytes[i])) continue
      const copy = new Uint8Array(bytes)
      this.assets.set(path, copy)
      set.set(path, copy)
    }
    if (!clear && !remove.length && !set.size) return
    this.assetsRetried = false
    if (this.active?.revision === this.revision) this.revision++
    if (this.ready) this.post({ type: 'assets', clear, remove, set })
  }

  scheduleCompile(project: Project) {
    return this.enqueue(project, true)
  }

  compileNow(project: Project) {
    return this.enqueue(project, false)
  }

  private enqueue(project: Project, debounce: boolean) {
    if (this.disposed) return
    if (project.projectId !== this.projectId) this.syncAssets(project.projectId, new Map())
    if (!this.worker) {
      this.initRetried = false
      this.assetsRetried = false
    }
    globalThis.clearTimeout(this.debounce)
    const revision = ++this.revision
    this.pending = { ...project, files: { ...project.files }, type: 'compile', revision }
    // During initialization or compilation the completion event drains the latest edit.
    if (debounce && !this.active && (!this.worker || this.ready)) {
      this.debounce = globalThis.setTimeout(() => this.dispatch(), 300)
    } else {
      this.dispatch()
    }
    return revision
  }

  private dispatch() {
    if (!this.pending || this.active) return
    if (!this.worker) return this.spawn()
    if (!this.ready) return
    this.active = this.pending
    this.pending = undefined
    this.watch()
    if (this.post(this.active)) this.options.onStatus?.({ type: 'compiling' })
  }

  private post(message: WorkerRequest) {
    try {
      this.worker!.postMessage(message)
      return true
    } catch (error) {
      this.fail(String(error), message.type)
      return false
    }
  }

  private spawn() {
    try {
      const absolute = this.options.resolveUrl ?? ((path: string) => new URL(path, document.baseURI).href)
      const { js, wasm, dependencies } = this.urls
      const urls = { js: absolute(js), wasm: absolute(wasm), dependencies: absolute(dependencies) }
      const worker = this.options.createWorker?.() ??
        new Worker(new URL('./compiler.worker.ts', import.meta.url), { type: 'module' })
      this.worker = worker
      worker.onmessage = ({ data }: MessageEvent<WorkerResponse>) => {
        if (worker === this.worker) this.receive(data)
      }
      worker.onerror = event => {
        event.preventDefault()
        if (worker === this.worker) this.fail(event.message || 'Compiler worker crashed')
      }
      worker.onmessageerror = () => {
        if (worker === this.worker) this.fail('Cannot deserialize compiler worker message')
      }
      this.watch()
      if (!this.post({ type: 'init', urls })) return
    } catch (error) {
      this.fail(String(error))
      return
    }
    this.options.onStatus?.({ type: 'loading' })
  }

  private receive(message: WorkerResponse) {
    if (message.type === 'failure') return this.fail(message.message, message.phase, message.revision)
    if (message.type === 'result' && message.revision !== this.active?.revision) return
    globalThis.clearTimeout(this.watchdog)
    if (message.type === 'ready') {
      this.ready = true
      this.initRetried = false
      if (this.assets.size && !this.post({ type: 'assets', clear: false, remove: [], set: this.assets })) return
    } else {
      this.active = undefined
      this.assetsRetried = false
      if (message.revision === this.revision) this.options.onResult(message)
    }
    if (this.pending) this.dispatch()
    else if (!this.active && !this.disposed) this.options.onStatus?.({ type: 'ready' })
  }

  private watch() {
    this.watchdog = globalThis.setTimeout(() => this.fail('Compiler timed out'), this.options.timeoutMs ?? 15_000)
  }

  private fail(message: string, phase: FailurePhase = !this.ready ? 'init' : this.active ? 'compile' : 'transport',
    revision = this.active?.revision) {
    const { active } = this
    this.stop()
    let exhausted = false
    if (phase === 'init') {
      exhausted = this.initRetried
      this.initRetried = true
    } else if (active && active.revision !== this.revision) {
      // Never replace a newer edit with an obsolete retry, or revive cancelled work.
      if (!this.pending) return
    } else {
      if (phase === 'assets' || !active) {
        // Asset replay happens after ready, before a compile can acknowledge it.
        exhausted = this.assetsRetried
        this.assetsRetried = true
      } else {
        exhausted = this.retriedRevision === active.revision
        this.retriedRevision = active.revision
      }
      if (active && !exhausted) this.pending = active
    }
    if (exhausted) {
      this.cancelPending()
      this.options.onStatus?.({ type: 'failed', phase, revision, message })
      return
    }
    this.options.onStatus?.({ type: 'restarting', phase, revision, message })
    if (!this.disposed) this.spawn()
  }

  private stop() {
    globalThis.clearTimeout(this.watchdog)
    this.worker?.terminate()
    this.worker = undefined
    this.active = undefined
    this.ready = false
  }

  dispose() {
    this.disposed = true
    this.cancelPending()
    this.stop()
    this.assets.clear()
  }
}
