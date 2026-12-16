import './style.css'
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
    void preview.show(current)
  }

  picker.onchange = () => { location.hash = picker.value }
  for (const control of [theme, locale, motion]) {
    control.onchange = () => preview.setPreferences(preferences())
  }
  reset.onclick = () => preview.show(current, true)
  document.querySelector<HTMLButtonElement>('#restart')!.onclick = () => preview.show(current)
  document.querySelector<HTMLButtonElement>('#toggle-source')!.onclick = () => toggleSource(current)
  window.addEventListener('hashchange', navigate)
  navigate()
}

start().catch(failure)
