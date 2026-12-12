import { VERSION, EL, TEXT, SET_TEXT, ATTR, INSERT, REMOVE, tagId, attrId, MAX_OPS } from "./build/schema.ts"

const HEADER_WORDS = 4
const FLAG = 0x80000000
const NULL_STRING = 0xffffffff

export function frameEncoder() {
  let words: Uint32Array | undefined
  let strings: string[] | undefined
  let used = HEADER_WORDS
  let count = 0

  function fail(message: string): never {
    // A caught writer error must not allow publication of the prefix.
    words = strings = undefined
    throw new Error(message)
  }

  function reserve(arity: number): Uint32Array {
    const out = words
    if (out === undefined) return fail("No active frame")
    if (count === MAX_OPS || arity > out.length - used) return fail("Frame capacity exceeded")
    used += arity
    count++
    return out
  }

  function checkId(id: number) {
    if (!Number.isInteger(id) || id < 0 || id > 0xffffffff) fail("Invalid frame logical id")
  }

  function checkString(value: string) {
    if (typeof value !== "string") fail("Invalid frame string")
  }

  function addString(value: string): number {
    const table = strings!
    const index = table.length
    table.push(value)
    return index
  }

  function nameWord(name: string | number): number {
    return typeof name === "string" ? FLAG + addString(name) : name
  }

  function writeText(opcode: number, id: number, value: string) {
    checkId(id)
    checkString(value)
    const out = reserve(3)
    out[used - 3] = opcode
    out[used - 2] = id
    out[used - 1] = addString(value)
  }

  return {
    begin(out: Uint32Array): void {
      if (words !== undefined) fail("Frame already active")
      if (out.length < HEADER_WORDS) fail("Frame capacity exceeded")
      words = out
      strings = []
      used = HEADER_WORDS
      count = 0
    },
    el(id: number, tag: string) {
      checkId(id)
      checkString(tag)
      const out = reserve(3)
      out[used - 3] = EL
      out[used - 2] = id
      out[used - 1] = nameWord(tagId(tag))
    },
    text(id: number, text: string) {
      writeText(TEXT, id, text)
    },
    setText(id: number, text: string) {
      writeText(SET_TEXT, id, text)
    },
    attr(id: number, name: string, value: string | null) {
      checkId(id)
      checkString(name)
      if (value !== null) checkString(value)
      const out = reserve(4)
      out[used - 4] = ATTR
      out[used - 3] = id
      out[used - 2] = nameWord(attrId(name))
      out[used - 1] = value === null ? NULL_STRING : addString(value)
    },
    insert(parent: number, id: number, before: number | null) {
      checkId(parent)
      checkId(id)
      if (before !== null) checkId(before)
      const out = reserve(4)
      // Append reserves a bit in the opcode, not a node ID.
      out[used - 4] = before === null ? INSERT + FLAG : INSERT
      out[used - 3] = parent
      out[used - 2] = id
      out[used - 1] = before === null ? 0 : before
    },
    remove(id: number) {
      checkId(id)
      const out = reserve(2)
      out[used - 2] = REMOVE
      out[used - 1] = id
    },
    finish(): [number, string[]] {
      const out = words
      const table = strings
      if (out === undefined || table === undefined) return fail("No active frame")
      out[0] = VERSION
      out[1] = count
      out[2] = used
      out[3] = table.length
      words = strings = undefined
      return [used, table]
    },
    get length(): number {
      return count
    }
  }
}
