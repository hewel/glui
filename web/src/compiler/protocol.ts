import type { Diagnostic, Manifest } from '../types'

export type CompilerUrls = NonNullable<Manifest['compiler']>

export interface Project {
  projectId: string
  entry: string
  files: Readonly<Record<string, string>>
}

export type CompileRequest = Project & { type: 'compile'; revision: number }

export type WorkerRequest =
  | { type: 'init'; urls: CompilerUrls }
  | { type: 'assets'; clear: boolean; remove: string[]; set: Map<string, Uint8Array> }
  | CompileRequest

export type CompileOutput = { diagnostics: Diagnostic[] } & (
  | { ok: true; bytes: Uint8Array<ArrayBuffer> }
  | { ok: false }
)

export type CompileResult = CompileOutput & { type: 'result'; revision: number; projectId: string }

export type FailurePhase = WorkerRequest['type'] | 'transport'

export type WorkerResponse =
  | { type: 'ready' }
  | { type: 'failure'; phase: FailurePhase; revision?: number; message: string }
  | CompileResult
