import type * as Bindings from '../../generated/runtime/glui_runtime_web'
import type { Example, Manifest, Preferences } from '../types'

export async function fetchFile(url: string, signal?: AbortSignal) {
  const response = await fetch(url, { signal })
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`)
  return response
}

const cache = new Map<string, Promise<Uint8Array>>()
function bytes(url: string) {
  let pending = cache.get(url)
  if (!pending) {
    pending = fetchFile(url).then(async response => new Uint8Array(await response.arrayBuffer()))
    cache.set(url, pending)
    pending.catch(() => cache.delete(url))
  }
  return pending
}

async function initialize({ js, wasm }: Manifest['runtime']) {
  const url = new URL(js, document.baseURI).href
  // The deployed manifest selects the content-versioned binding URL.
  const module: typeof Bindings = await import(/* @vite-ignore */ url)
  await module.default({ module_or_path: new URL(wasm, document.baseURI) })
  return module.WebApp
}

export class Runtime {
  private binding?: Promise<typeof Bindings.WebApp>
  private app?: Bindings.WebApp
  private current?: string
  private registered = new Set<string>()
  private revision = 0
  private preferences: Preferences

  constructor(private canvas: HTMLCanvasElement, private manifest: Manifest, preferences: Preferences) {
    this.preferences = preferences
  }

  async mount(example: Example, reset = false) {
    const revision = ++this.revision
    this.binding ??= initialize(this.manifest.runtime).catch(error => {
      this.binding = undefined
      throw error
    })
    const fonts = example.fonts.map(tag => this.manifest.fonts[tag]).filter(url => !this.registered.has(url))
    const [App, pkg, blobs] = await Promise.all([this.binding, bytes(example.artifact), Promise.all(fonts.map(bytes))])
    if (revision !== this.revision) return false

    const { memoryFiles, clipboardWrite } = example.capabilities
    try {
      if (this.app) {
        // Initial effects run during replacement, so apply the incoming policy first.
        this.app.set_capabilities(memoryFiles, clipboardWrite)
        if (reset) this.app.reset_storage()
        if (!reset && memoryFiles && this.current === example.id) {
          this.app.replace_package_with_storage(pkg, true)
        } else {
          this.app.replace_package(pkg)
        }
      } else {
        // The runtime uploads full CPU frames with putImageData. Request a
        // software backing store before WebApp acquires the context: Chromium
        // can otherwise drop the first upload after a backing-store resize.
        this.canvas.getContext('2d', { willReadFrequently: true })
        this.app = new App(this.canvas, pkg)
        this.app.set_capabilities(memoryFiles, clipboardWrite)
      }
      for (const [i, font] of blobs.entries()) {
        if (!this.app.register_font(font)) throw new Error(`Cannot register ${fonts[i]}`)
        this.registered.add(fonts[i])
      }
      this.setPreferences(this.preferences)
      this.visibility()
      this.current = example.id
      return true
    } catch (error) {
      this.dispose()
      throw error
    }
  }

  setPreferences(preferences: Preferences) {
    this.preferences = preferences
    this.app?.set_preferences(preferences.dark, preferences.reducedMotion, undefined, preferences.locale)
  }

  resize(width: number, height: number) {
    this.app?.resize(width, height, window.devicePixelRatio)
  }

  visibility() {
    this.app?.set_visibility(!document.hidden)
  }

  dispose() {
    this.revision++
    this.app?.dispose()
    this.app?.free()
    this.app = undefined
    this.current = undefined
    this.registered.clear()
  }
}
