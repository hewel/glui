import type { CompileOutput, CompilerUrls, WorkerRequest, WorkerResponse } from './protocol'

interface Compiler {
  clear_assets(): void
  remove_asset(path: string): void
  set_asset(path: string, bytes: Uint8Array): void
  compile(entry: string, files: Record<string, string>): CompileOutput
}

async function initialize({ js, wasm, dependencies }: CompilerUrls): Promise<Compiler> {
  const [binding, packages] = await Promise.all([
    import(/* @vite-ignore */ js).then(async module => {
      await module.default({ module_or_path: wasm })
      return module
    }),
    fetch(dependencies).then(response => {
      if (!response.ok) throw new Error(`${dependencies}: HTTP ${response.status}`)
      return response.json()
    }),
  ])
  return new binding.GluiCompiler(packages)
}

function send(message: WorkerResponse) {
  // wasm-bindgen returns owned JS bytes, not a view into linear memory.
  const transfer = message.type === 'result' && message.ok ? [message.bytes.buffer] : []
  self.postMessage(message, { transfer })
}

// The client waits for ready before sending any assets or source snapshots.
let compiler: Compiler
self.onmessage = async ({ data }: MessageEvent<WorkerRequest>) => {
  try {
    switch (data.type) {
      case 'init':
        compiler = await initialize(data.urls)
        send({ type: 'ready' })
        break
      case 'assets':
        if (data.clear) compiler.clear_assets()
        for (const path of data.remove) compiler.remove_asset(path)
        for (const [path, bytes] of data.set) compiler.set_asset(path, bytes)
        break
      case 'compile':
        send({ type: 'result', revision: data.revision, projectId: data.projectId,
          ...compiler.compile(data.entry, data.files) })
        break
    }
  } catch (error) {
    const message = Array.isArray(error)
      ? error.map(d => d?.title ? `${d.title}: ${d.message}` : String(d)).join('\n')
      : String(error)
    send({ type: 'failure', phase: data.type, message,
      revision: data.type === 'compile' ? data.revision : undefined })
    self.close()
  }
}
