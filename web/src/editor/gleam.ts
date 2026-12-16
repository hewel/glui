import { HighlightStyle, StreamLanguage, syntaxHighlighting } from '@codemirror/language'
import { tags } from '@lezer/highlight'

const language = StreamLanguage.define({
  startState: () => ({ string: false }),
  languageData: { commentTokens: { line: '//' } },
  token(stream, state) {
    if (!state.string) {
      if (stream.eatSpace()) return null
      if (stream.match('//')) {
        stream.skipToEnd()
        return 'comment'
      }
      if (stream.match(/^(?:as|assert|case|const|echo|fn|if|import|let|opaque|panic|pub|todo|type|use)\b/)) return 'keyword'
      if (stream.match(/^[A-Z]\w*/)) return 'typeName'
      if (stream.match(/^[a-z_]\w*/)) return stream.peek() === '(' ? 'variableName.function' : 'variableName'
      if (stream.match(/^(?:0[xX][\da-fA-F_]+|0[bB][01_]+|0[oO][0-7_]+|\d[\d_]*(?:\.\d+)?(?:[eE][+-]?\d+)?)/)) return 'number'
      if (stream.match(/^[-+*/=<>|&!%]+/)) return 'operator'
      if (stream.next() !== '"') return null
      state.string = true
    }
    while (!stream.eol()) {
      const ch = stream.next()
      if (ch === '\\') stream.next()
      if (ch === '"') {
        state.string = false
        break
      }
    }
    return 'string'
  },
})

export const gleam = [language, syntaxHighlighting(HighlightStyle.define([
  { tag: tags.comment, color: 'var(--syntax-comment)', fontStyle: 'italic' },
  { tag: [tags.keyword, tags.operator], color: 'var(--syntax-keyword)' },
  { tag: tags.typeName, color: 'var(--syntax-type)' },
  { tag: tags.number, color: 'var(--syntax-number)' },
  { tag: tags.string, color: 'var(--syntax-string)' },
  { tag: tags.function(tags.variableName), color: 'var(--syntax-fn)' },
]))]
