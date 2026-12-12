export const tabs = [["controls", "基础控件"], ["colors", "色彩列表"], ["type", "文字排版"]] as const
export const patterns = [["wave", "波形"], ["steps", "阶梯"], ["peak", "山峰"]] as const
export const alignments = [["left", "左对齐"], ["center", "居中"], ["right", "右对齐"]] as const
export const sizes = [32, 48, 64] as const

export type Ink = { name: string; hex: string }
export const inks: readonly Ink[] = [
  { name: "深海蓝", hex: "#155E75" },
  { name: "松石绿", hex: "#08756B" },
  { name: "苔藓绿", hex: "#526B35" },
  { name: "赭石", hex: "#94512D" },
  { name: "朱砂红", hex: "#B43D36" },
  { name: "桑葚紫", hex: "#813D69" },
  { name: "鸢尾紫", hex: "#634AA1" },
  { name: "靛蓝", hex: "#354B96" },
  { name: "湖蓝", hex: "#176D96" },
  { name: "松针绿", hex: "#236044" },
  { name: "可可棕", hex: "#70483D" },
  { name: "石墨灰", hex: "#35404C" }
]

export function matching(query: string, reversed: boolean): readonly Ink[] {
  const needle = query.trim().toUpperCase()
  if (!needle) return reversed ? [...inks].reverse() : inks
  const matches = inks.filter(({ name, hex }) => name.includes(needle) || hex.includes(needle))
  return reversed ? matches.reverse() : matches
}
