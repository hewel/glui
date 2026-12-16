import type { CompileRequest, CompileResult, CompilerUrls, Project, WorkerRequest, WorkerResponse } from './protocol'

export type CompilerStatus =
  | { type: 'loading' | 'ready' | 'compiling' }
  | { type: 'restarting' | 'failed'; message: string }

interface Options {
  onResult(result: CompileResult): void
  onStatus?(status: CompilerStatus): void
  timeoutMs?: number
}

export class CompilerClient {
  private worker?: Worker
  private ready = false
  private disposed = false
  private restarting = false
  private revision = 0
  private active?: CompileRequest
  private pending?: CompileRequest
  private debounce?: number
  private watchdog?: number
  private projectId?: string
  private assets = new Map<string, Uint8Array>()

  constructor(private urls: CompilerUrls, private options: Options) {}

  /** Supply the complete priv/ map. Keep owned copies for recovery, even if callers edit in place. */
  syncAssets(projectId: string, assets: ReadonlyMap<string, Uint8Array>) {
    if (this.disposed) return
    const clear = projectId !== this.projectId
    if (clear) {
      this.projectId = projectId
      this.assets.clear()
      this.pending = undefined
      window.clearTimeout(this.debounce)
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
    if (this.active && !this.pending) this.revision++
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
    window.clearTimeout(this.debounce)
    const revision = ++this.revision
    this.pending = { ...project, files: { ...project.files }, type: 'compile', revision }
    // During initialization or compilation the completion event drains the latest edit.
    if (debounce && !this.active && (!this.worker || this.ready)) {
      this.debounce = window.setTimeout(() => this.dispatch(), 300)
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
    this.post(this.active)
    this.options.onStatus?.({ type: 'compiling' })
  }

  private post(message: WorkerRequest) {
    this.worker!.postMessage(message)
  }

  private spawn() {
    try {
      const absolute = (path: string) => new URL(path, document.baseURI).href
      const { js, wasm, dependencies } = this.urls
      const urls = { js: absolute(js), wasm: absolute(wasm), dependencies: absolute(dependencies) }
      const worker = new Worker(new URL('./compiler.worker.ts', import.meta.url), { type: 'module' })
      this.worker = worker
      worker.onmessage = ({ data }: MessageEvent<WorkerResponse>) => {
        if (worker === this.worker) this.receive(data)
      }
      worker.onerror = event => {
        event.preventDefault()
        if (worker === this.worker) this.fail(event.message || 'Compiler worker crashed')
      }
      this.watch()
      this.post({ type: 'init', urls })
    } catch (error) {
      this.fail(String(error))
      return
    }
    this.options.onStatus?.({ type: 'loading' })
  }

  private receive(message: WorkerResponse) {
    if (message.type === 'failure') return this.fail(message.message)
    if (message.type === 'ready') {
      window.clearTimeout(this.watchdog)
      this.ready = true
      if (this.assets.size) this.post({ type: 'assets', clear: false, remove: [], set: this.assets })
    } else {
      if (message.revision !== this.active?.revision) return
      window.clearTimeout(this.watchdog)
      this.active = undefined
      this.restarting = false
      if (message.revision === this.revision) this.options.onResult(message)
    }
    if (this.pending) this.dispatch()
    else if (!this.active && !this.disposed) this.options.onStatus?.({ type: 'ready' })
  }

  private watch() {
    this.watchdog = window.setTimeout(() => this.fail('Compiler timed out'), this.options.timeoutMs ?? 15_000)
  }

  private fail(message: string) {
    // Retry the newest snapshot once. A deterministic trap must not create a restart loop.
    if (this.active?.revision === this.revision) this.pending = this.active
    this.stop()
    if (this.restarting) {
      this.restarting = false
      this.pending = undefined
      this.options.onStatus?.({ type: 'failed', message })
      return
    }
    this.restarting = true
    this.options.onStatus?.({ type: 'restarting', message })
    if (!this.disposed) this.spawn()
  }

  private stop() {
    window.clearTimeout(this.watchdog)
    this.worker?.terminate()
    this.worker = undefined
    this.active = undefined
    this.ready = false
  }

  dispose() {
    this.disposed = true
    window.clearTimeout(this.debounce)
    this.stop()
    this.pending = undefined
    this.assets.clear()
  }
}
