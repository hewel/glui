import type { Text } from '@codemirror/state'
import type { Diagnostic as LintItem } from '@codemirror/lint'
import type { Diagnostic, DiagnosticSpan } from '../types'

// CodeMirror normalizes CRLF to a single line break. Both its line lengths
// and the compiler's columns count UTF-16 units, not bytes or code points.
export function range(doc: Text, span: DiagnosticSpan) {
  function offset(line: number, column: number) {
    if (line >= doc.lines) return doc.length
    const row = doc.line(Math.max(0, Math.trunc(line) || 0) + 1)
    return row.from + Math.min(row.length, Math.max(0, Math.trunc(column) || 0))
  }
  const from = offset(span.startLine, span.startColumnUtf16)
  return { from, to: Math.max(from, offset(span.endLine, span.endColumnUtf16)) }
}

export function describe(item: Diagnostic) {
  return [item.title, item.message, item.hint].filter(Boolean).join('\n')
}

export function lintItems(doc: Text, path: string, diagnostics: Diagnostic[]) {
  const items: LintItem[] = []
  for (const item of diagnostics) {
    if (item.path !== path || !item.span) continue
    items.push({ ...range(doc, item.span), severity: item.severity, message: describe(item) })
  }
  return items
}
