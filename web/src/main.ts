import './style.css'
import type { Editor } from './editor/editor'
import type { Manifest, Preferences } from './types'
import { fetchFile } from './runtime/loader'
import { createPreview, failure } from './shell/preview'
import { showSource, toggleSource } from './shell/source'

const theme = document.querySelector<HTMLSelectElement>('#theme')!
const locale = document.querySelector<HTMLSelectElement>('#locale')!
const motion = document.querySelector<HTMLInputElement>('#motion')!
const picker = document.querySelector<HTMLSelectElement>('#picker')!
const reset = document.querySelector<HTMLButtonElement>('#reset')!
const nav = document.querySelector('nav')!
motion.checked = matchMedia('(prefers-reduced-motion: reduce)').matches

function preferences(): Preferences {
  document.documentElement.dataset.theme = theme.value
  document.documentElement.style.colorScheme = theme.value === 'system' ? 'light dark' : theme.value
  return {
    dark: theme.value === 'system' ? undefined : theme.value === 'dark',
    reducedMotion: motion.checked,
    locale: locale.value,
  }
}

async function start() {
  const manifest: Manifest = await (await fetchFile('./manifest.json')).json()
  const preview = createPreview(manifest, preferences())
  const links = new Map<string, HTMLAnchorElement>()
  const groups = new Map<string, HTMLOptGroupElement>()
  for (const example of manifest.examples) {
    let group = groups.get(example.group)
    if (!group) {
      group = document.createElement('optgroup')
      group.label = example.group
      groups.set(example.group, group)
      picker.append(group)
      const heading = document.createElement('h2')
      heading.textContent = example.group
      nav.append(heading)
    }
    group.append(new Option(example.title, example.id))
    const link = document.createElement('a')
    link.href = `#${example.id}`
    link.textContent = example.title
    nav.append(link)
    links.set(example.id, link)
  }

  let current = manifest.examples[0]
  const edit = document.querySelector<HTMLButtonElement>('#edit')!
  const pane = document.querySelector<HTMLElement>('#playground')!
  const source = document.querySelector<HTMLElement>('#source')!
  const message = document.querySelector<HTMLElement>('#compile-status')!
  edit.hidden = !manifest.compiler || import.meta.env.VITE_GLUI_WEB_COMPILER === '0'
  let editor: Editor | undefined
  let generation = 0
  let mounted: Promise<void>

  async function updateEditor() {
    const id = ++generation
    editor?.close()
    edit.setAttribute('aria-expanded', String(!pane.hidden))
    if (import.meta.env.VITE_GLUI_WEB_COMPILER === '0' || pane.hidden || !manifest.compiler) return
    message.textContent = 'Loading compiler…'
    try {
      const [module] = await Promise.all([import('./editor/editor'), mounted])
      if (id !== generation) return
      editor ??= module.createEditor(manifest.compiler, preview.replacePackage)
      await editor.open(current)
    } catch (error) {
      if (id === generation) message.textContent = `Could not open editor: ${error}`
    }
  }

  window.addEventListener('pagehide', event => {
    if (!event.persisted) {
      generation++
      editor?.dispose()
    }
  })
  function navigate() {
    links.get(current.id)?.removeAttribute('aria-current')
    current = manifest.examples.find(item => item.id === location.hash.slice(1)) ?? manifest.examples[0]
    if (location.hash !== `#${current.id}`) history.replaceState(null, '', `#${current.id}`)
    picker.value = current.id
    links.get(current.id)!.setAttribute('aria-current', 'page')
    document.title = `${current.title} · GLUI Showcase`
    document.querySelector('h1')!.textContent = current.title
    document.querySelector('#description')!.textContent = current.description
    document.querySelector<HTMLElement>('#badge')!.hidden = reset.hidden = !current.capabilities.memoryFiles
    void showSource(current)
    mounted = preview.show(current)
    void updateEditor()
  }

  picker.onchange = () => { location.hash = picker.value }
  for (const control of [theme, locale, motion]) {
    control.onchange = () => preview.setPreferences(preferences())
  }
  reset.onclick = () => preview.restart(current, true)
  document.querySelector<HTMLButtonElement>('#restart')!.onclick = () => preview.restart(current)
  document.querySelector<HTMLButtonElement>('#toggle-source')!.onclick = () => {
    if (!pane.hidden) edit.click()
    toggleSource(current)
  }
  edit.onclick = () => {
    if (!source.hidden) toggleSource(current)
    pane.hidden = !pane.hidden
    if (pane.hidden) mounted = preview.show(current)
    void updateEditor()
  }
  window.addEventListener('hashchange', navigate)
  navigate()
}

start().catch(failure)
