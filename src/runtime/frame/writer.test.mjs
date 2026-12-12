import { expect, test } from "bun:test"
import { frameEncoder } from "../../../frame.ts"
import { INSERT, MAX_OPS, TEXT, VERSION } from "../../../build/schema.ts"

test("an exact-fit text frame keeps index zero distinct from an empty string", () => {
  const writer = frameEncoder()
  const words = new Uint32Array(7)
  writer.begin(words)
  writer.text(0xffffffff, "")
  expect(writer.length).toBe(1)
  const result = writer.finish()
  expect(result).toEqual([7, [""]])
  expect([...words]).toEqual([VERSION, 1, 7, 1, TEXT, 0xffffffff, 0])

  const empty = new Uint32Array(4)
  writer.begin(empty)
  expect(writer.finish()).toEqual([4, []])
  expect([...empty]).toEqual([VERSION, 0, 4, 0])
  expect(result[1]).toEqual([""])
})

test("overflow by a single word poisons the frame even if the exception is caught", () => {
  const writer = frameEncoder()
  writer.begin(new Uint32Array(8))
  writer.remove(1)
  expect(() => writer.text(2, "tail")).toThrow("Frame capacity exceeded")
  expect(() => writer.finish()).toThrow("No active frame")
})

test("the operation limit applies even if more words fit", () => {
  const writer = frameEncoder()
  writer.begin(new Uint32Array(4 + 2 * (MAX_OPS + 1)))
  for (let i = 0; i < MAX_OPS; i++) writer.remove(i)
  expect(writer.length).toBe(MAX_OPS)
  expect(() => writer.remove(MAX_OPS)).toThrow("Frame capacity exceeded")
  expect(() => writer.finish()).toThrow("No active frame")
})

test("all u32 anchors are available; append is a separate opcode flag", () => {
  const writer = frameEncoder()
  const words = new Uint32Array(12)
  writer.begin(words)
  writer.insert(0, 1, 0xffffffff)
  writer.insert(0, 2, null)
  expect(writer.finish()).toEqual([12, []])
  expect([...words.slice(4)]).toEqual([INSERT, 0, 1, 0xffffffff, INSERT + 0x80000000, 0, 2, 0])

  writer.begin(new Uint32Array(8))
  expect(() => writer.insert(0, 1, 0x1_0000_0000)).toThrow("Invalid frame logical id")
  expect(() => writer.finish()).toThrow("No active frame")
})
