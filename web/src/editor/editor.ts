import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands'
import { setDiagnostics } from '@codemirror/lint'
import { EditorState } from '@codemirror/state'
import { EditorView, keymap, lineNumbers } from '@codemirror/view'
import type { CompilerUrls } from '../compiler/protocol'
import { Playground } from '../shell/project'
import type { Diagnostic, Example } from '../types'
import { describe, lintItems, range } from './diagnostics'
import { gleam } from './gleam'

export interface Editor {
  open(example: Example): Promise<void>
  close(): void
  dispose(): void
}

export function createEditor(urls: CompilerUrls, replace: (bytes: Uint8Array) => void): Editor {
  const parent = document.querySelector<HTMLElement>('#editor')!
  const tabs = document.querySelector<HTMLElement>('#files')!
  const tools = document.querySelector<HTMLElement>('#tools')!
  const status = document.querySelector<HTMLElement>('#compile-status')!
  const list = document.querySelector<HTMLElement>('#diagnostics')!
  const auto = document.querySelector<HTMLInputElement>('#auto')!
  const remove = document.querySelector<HTMLButtonElement>('#delete')!
  const restore = document.querySelector<HTMLButtonElement>('#restore')!
  const project = new Playground(urls, replace, render)
  const states = new Map<string, EditorState>()
  let active = ''
  let view: EditorView | undefined
  let displayed: Diagnostic[] | undefined

  function run() {
    void project.run()
    return true
  }

  const extensions = [gleam, lineNumbers(), history(), EditorState.tabSize.of(2),
    EditorView.contentAttributes.of({ 'aria-label': 'Gleam editor', spellcheck: 'false' }),
    keymap.of([{ key: 'Mod-Enter', run }, { key: 'Mod-s', run }, indentWithTab,
      ...defaultKeymap, ...historyKeymap]),
    EditorView.updateListener.of(update => {
      if (!update.docChanged) return
      project.files[active] = update.state.doc.toString()
      project.changed()
    }),
  ]

  function mark() {
    if (!view) return
    const { state } = view
    view.dispatch(setDiagnostics(state, lintItems(state.doc, active, project.diagnostics)))
  }

  function select(path: string) {
    if (active !== path) {
      if (view && active) states.set(active, view.state)
      active = path
      const state = states.get(path) ?? EditorState.create({ doc: project.files[path], extensions })
      if (view) view.setState(state)
      else view = new EditorView({ parent, state })
      remove.disabled = active === project.entry
      tabs.replaceChildren()
      for (const file of Object.keys(project.files)) {
        const button = document.createElement('button')
        button.textContent = file.slice(4)
        button.title = file
        button.setAttribute('aria-pressed', String(file === path))
        button.onclick = () => select(file)
        tabs.append(button)
        if (file === path) button.scrollIntoView({ block: 'nearest', inline: 'nearest' })
      }
      mark()
    }
    view?.focus()
  }

  function render() {
    if (!view) return
    const dirty = project.dirty
    restore.disabled = !dirty
    status.textContent = (dirty ? 'Modified · ' : '') + project.status
    list.replaceChildren()
    if (project.error) {
      const error = document.createElement('div')
      error.className = 'error'
      error.textContent = project.error
      list.append(error)
    }
    if (displayed !== project.diagnostics) {
      // A document change renders from inside CodeMirror's update listener.
      if (displayed?.length || project.diagnostics.length) queueMicrotask(mark)
      displayed = project.diagnostics
    }
    for (const item of project.diagnostics) {
      const { path, span } = item
      const row = document.createElement('button')
      row.className = item.severity
      const location = span ? `:${span.startLine + 1}:${span.startColumnUtf16 + 1}` : ''
      row.textContent = `${path ?? item.phase}${location} · ${describe(item)}`
      if (path && Object.hasOwn(project.files, path)) {
        row.onclick = () => {
          select(path)
          if (!view || !span) return
          const { from } = range(view.state.doc, span)
          view.dispatch({ selection: { anchor: from }, effects: EditorView.scrollIntoView(from, { y: 'center' }) })
        }
      } else row.disabled = true
      list.append(row)
    }
  }

  document.querySelector<HTMLButtonElement>('#run')!.onclick = run
  auto.onchange = () => project.setAuto(auto.checked)
  document.querySelector<HTMLButtonElement>('#add')!.onclick = () => {
    const name = prompt('Module name, e.g. helpers or utils/format')?.trim()
    if (!name) return
    const path = `src/${name}.gleam`
    if (!/^[a-z][a-z0-9_]*(?:\/[a-z][a-z0-9_]*)*$/.test(name)) {
      alert('Use lowercase module names starting with a letter. Separate folders with /.')
      return
    }
    if (Object.hasOwn(project.files, path)) return alert(`${path} already exists.`)
    project.files[path] = ''
    project.changed()
    select(path)
  }
  remove.onclick = () => {
    if (active === project.entry || !confirm(`Delete ${active}?`)) return
    delete project.files[active]
    states.delete(active)
    active = ''
    project.changed()
    select(project.entry)
  }
  restore.onclick = () => {
    if (!confirm('Discard changes to all files in this example?')) return
    states.clear()
    active = ''
    project.reset()
    select(project.entry)
  }

  function close() {
    project.close()
    view?.destroy()
    view = undefined
    active = ''
    displayed = undefined
    states.clear()
    tabs.replaceChildren()
    list.replaceChildren()
    tools.hidden = true
  }

  return {
    async open(example) {
      if (!await project.open(example)) return
      tools.hidden = false
      select(project.entry)
      run()
    },
    close,
    dispose() {
      close()
      project.dispose()
      auto.onchange = null
      for (const button of tools.querySelectorAll('button')) button.onclick = null
    },
  }
}
