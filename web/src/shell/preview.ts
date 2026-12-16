import { Runtime } from '../runtime/loader'
import type { Example, Manifest, Preferences } from '../types'

const canvas = document.querySelector('canvas')!
const status = document.querySelector('#status')!
const banner = document.querySelector<HTMLElement>('#error')!
const size = document.querySelector('#size')!

export function failure(error: unknown) {
  status.textContent = 'Preview unavailable'
  banner.textContent = `${error instanceof Error ? error.message : error}. Try Restart or choose another example.`
  banner.hidden = false
}

export function createPreview(manifest: Manifest, preferences: Preferences) {
  const runtime = new Runtime(canvas, manifest, preferences)
  const controller = new AbortController()
  const { signal } = controller
  let active = 0
  let lastPackage: Uint8Array | undefined
  let memoryFiles = false

  function replacePackage(bytes: Uint8Array, reset = false) {
    // Keep the loader responsible for mounting, fonts and disposal. Only the
    // already-mounted WebApp supports a non-destructive package swap.
    const app = runtime['app']
    if (!app) throw new Error('Restart the preview before running')
    if (reset) app.reset_storage()
    if (memoryFiles && !reset) app.replace_package_with_storage(bytes, true)
    else app.replace_package(bytes)
    lastPackage = bytes
    banner.hidden = true
    status.textContent = 'Running'
  }

  function syncSize() {
    const { width, height } = canvas.getBoundingClientRect()
    if (!width || !height) return
    size.textContent = `${Math.round(width)} × ${Math.round(height)} · ${devicePixelRatio}x`
    try { runtime.resize(width, height) } catch (error) { failure(error) }
  }
  function watchResolution() {
    matchMedia(`(resolution: ${devicePixelRatio}dppx)`).addEventListener('change', () => {
      syncSize()
      watchResolution()
    }, { once: true, signal })
  }
  const observer = new ResizeObserver(syncSize)
  observer.observe(canvas)
  watchResolution()
  document.addEventListener('visibilitychange', () => runtime.visibility(), { signal })
  window.addEventListener('pagehide', event => {
    if (event.persisted) return
    controller.abort()
    observer.disconnect()
    runtime.dispose()
  }, { signal })

  return {
    setPreferences: (value: Preferences) => runtime.setPreferences(value),
    replacePackage,
    restart(example: Example, reset = false) {
      if (!lastPackage) return this.show(example, reset)
      try { replacePackage(lastPackage, reset) } catch (error) { failure(error) }
    },
    async show(example: Example, reset = false) {
      const request = ++active
      lastPackage = undefined
      memoryFiles = example.capabilities.memoryFiles
      const [width, height] = example.viewport ?? [680, 480]
      canvas.style.width = `${width}px`
      canvas.style.height = `${height}px`
      canvas.setAttribute('aria-label', `${example.title} preview`)
      canvas.style.visibility = 'hidden'
      banner.hidden = true
      status.textContent = 'Loading preview…'
      try {
        if (!await runtime.mount(example, reset)) return
        canvas.style.visibility = 'visible'
        status.textContent = 'Running'
        syncSize()
      } catch (error) {
        if (request === active) failure(error)
      }
    },
  }
}
