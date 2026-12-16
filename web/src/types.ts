type Font = 'latin' | 'cjk-demo' | 'mono' | 'rtl'

export interface AssetEntry {
  /** Path relative to the project's priv/ directory. */
  path: string
  url: string
}

export interface DiagnosticSpan {
  startByte: number
  endByte: number
  startLine: number
  startColumnUtf16: number
  endLine: number
  endColumnUtf16: number
}

export interface RelatedLocation {
  path: string
  span: DiagnosticSpan
  message: string | null
}

export interface Diagnostic {
  severity: 'error' | 'warning'
  phase: 'parse' | 'type' | 'lower' | 'bundle'
  title: string
  message: string
  hint: string | null
  path: string | null
  span: DiagnosticSpan | null
  related: RelatedLocation[]
}

export interface Example {
  id: string
  title: string
  description: string
  group: string
  project: string
  entry: string
  files: string[]
  fonts: Font[]
  capabilities: { memoryFiles: boolean; clipboardWrite: boolean }
  viewport?: [number, number]
  artifact: string
  source: string
  privAssets?: AssetEntry[]
}

export interface Manifest {
  version: string
  runtime: { js: string; wasm: string }
  compiler?: { js: string; wasm: string; dependencies: string }
  fonts: Record<Font, string>
  examples: Example[]
}

export interface Preferences {
  dark?: boolean
  reducedMotion: boolean
  locale: string
}
