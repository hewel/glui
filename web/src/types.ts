type Font = 'latin' | 'cjk-demo' | 'mono' | 'rtl'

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
}

export interface Manifest {
  version: string
  runtime: { js: string; wasm: string }
  fonts: Record<Font, string>
  examples: Example[]
}

export interface Preferences {
  dark?: boolean
  reducedMotion: boolean
  locale: string
}
