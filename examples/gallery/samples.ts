import { inks, type Ink } from "./inks.generated.ts"

export { inks, type Ink }

export const tabs = [["controls", "基础控件"], ["colors", "色彩列表"], ["type", "文字排版"]] as const
export const patterns = [["wave", "波形"], ["steps", "阶梯"], ["peak", "山峰"]] as const
export const alignments = [["left", "左对齐"], ["center", "居中"], ["right", "右对齐"]] as const
export const sizes = [32, 48, 64] as const

export function matching(query: string, reversed: boolean): readonly Ink[] {
  const needle = query.trim().toUpperCase()
  if (!needle) return reversed ? [...inks].reverse() : inks
  const matches = inks.filter(({ name, hex }) => name.toUpperCase().includes(needle) || hex.includes(needle))
  return reversed ? matches.reverse() : matches
}
