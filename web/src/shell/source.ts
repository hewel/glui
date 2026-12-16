import { fetchFile } from '../runtime/loader'
import type { Example } from '../types'

const pane = document.querySelector<HTMLElement>('#source')!
const toggle = document.querySelector<HTMLButtonElement>('#toggle-source')!
const tabs = document.querySelector('#tabs')!
const code = document.querySelector('pre')!
let request: AbortController | undefined

export async function showSource(example: Example) {
  request?.abort()
  toggle.setAttribute('aria-expanded', String(!pane.hidden))
  if (pane.hidden) return
  request = new AbortController()
  const { signal } = request
  tabs.replaceChildren()
  code.textContent = 'Loading source…'
  try {
    const files: Record<string, string> = await (await fetchFile(example.source, signal)).json()
    if (signal.aborted) return
    let active: HTMLButtonElement | undefined
    for (const file of example.files) {
      const button = document.createElement('button')
      button.textContent = file.slice(4)
      button.title = file
      button.onclick = () => {
        active?.setAttribute('aria-pressed', 'false')
        active = button
        button.setAttribute('aria-pressed', 'true')
        code.textContent = files[file]
        code.scrollTo(0, 0)
      }
      tabs.append(button)
      if (!active) button.click()
    }
  } catch (error) {
    if (!signal.aborted) code.textContent = `Could not load source: ${error}`
  }
}

export function toggleSource(example: Example) {
  pane.hidden = !pane.hidden
  void showSource(example)
}
