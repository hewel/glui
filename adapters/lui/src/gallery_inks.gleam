// Generated from examples/gallery/inks.json by examples/gallery/generate.mjs.
pub type Ink {
  Ink(name: String, hex: String)
}

pub const default_ink: Ink = Ink("深海蓝", "#155E75")

pub const inks: List(Ink) = [
  default_ink,
  Ink("松石绿", "#08756B"),
  Ink("苔藓绿", "#526B35"),
  Ink("赭石", "#94512D"),
  Ink("朱砂红", "#B43D36"),
  Ink("桑葚紫", "#813D69"),
  Ink("鸢尾紫", "#634AA1"),
  Ink("靛蓝", "#354B96"),
  Ink("湖蓝", "#176D96"),
  Ink("松针绿", "#236044"),
  Ink("可可棕", "#70483D"),
  Ink("石墨灰", "#35404C"),
]
