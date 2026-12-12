import gleam/float
import gleam/int
import gleam/list
import gleam/option.{None, Some}
import gleam/string
import ibex_blitz
import lui/component
import lui/html
import lui/step
import lui/view.{type Node}

type Tab {
  Controls
  Colors
  Typography
}

type Pattern {
  Wave
  Steps
  Peak
}

type Alignment {
  Left
  Center
  Right
}

type Ink {
  Ink(name: String, hex: String)
}

type Model {
  Model(
    tab: Tab,
    dark: Bool,
    pattern: Pattern,
    count: Int,
    round: Bool,
    expanded: Bool,
    inverted: Bool,
    ink: Ink,
    query: String,
    reversed: Bool,
    scrolled: Bool,
    title: String,
    size: Int,
    alignment: Alignment,
    bold: Bool,
  )
}

type Msg {
  SelectTab(Tab)
  ToggleTheme
  Reset
  SelectPattern(Pattern)
  ChangeCount(Int)
  ToggleRound
  ToggleOptions
  ToggleInvert
  SelectInk(Ink)
  Search(String)
  Reverse
  PaletteScrolled(Bool)
  SetTitle(String)
  SetSize(Int)
  SetAlignment(Alignment)
  ToggleBold
}

const min_count = 4

const max_count = 32

const default_ink = Ink("深海蓝", "#155E75")

const inks = [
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

const initial =
  Model(
    tab: Controls,
    dark: False,
    pattern: Wave,
    count: 20,
    round: True,
    expanded: False,
    inverted: False,
    ink: default_ink,
    query: "",
    reversed: False,
    scrolled: False,
    title: "潮汐 Tides",
    size: 48,
    alignment: Left,
    bold: True,
  )

fn update(model: Model, msg: Msg) -> Model {
  case msg {
    SelectTab(tab) ->
      Model(..model, tab: tab, scrolled: tab == model.tab && model.scrolled)
    ToggleTheme -> Model(..model, dark: !model.dark)
    Reset -> initial
    SelectPattern(pattern) -> Model(..model, pattern: pattern)
    ChangeCount(delta) ->
      Model(
        ..model,
        count: int.clamp(model.count + delta, min_count, max_count),
      )
    ToggleRound -> Model(..model, round: !model.round)
    ToggleOptions -> Model(..model, expanded: !model.expanded)
    ToggleInvert -> Model(..model, inverted: !model.inverted)
    SelectInk(ink) -> Model(..model, ink: ink)
    Search(query) ->
      Model(
        ..model,
        query: query,
        scrolled: query == model.query && model.scrolled,
      )
    Reverse -> Model(..model, reversed: !model.reversed)
    PaletteScrolled(scrolled) -> Model(..model, scrolled: scrolled)
    SetTitle(title) -> Model(..model, title: title)
    SetSize(size) -> Model(..model, size: size)
    SetAlignment(alignment) -> Model(..model, alignment: alignment)
    ToggleBold -> Model(..model, bold: !model.bold)
  }
}

fn render(model: Model) -> Node(Msg) {
  let theme = case model.dark {
    True -> "dark"
    False -> "light"
  }
  html.main([
    html.header([
      html.div([
        html.h1([html.text("Ibex Gallery")]),
        text_span("engine", "Lui"),
      ])
        |> html.class("brand"),
      html.div([
        toggle("theme", "深色模式", model.dark, ToggleTheme),
        text_button("reset", "全部重置", Reset) |> html.class("secondary"),
      ])
        |> html.class("tools"),
    ])
      |> html.class("top"),
    html.div([poster(model), editor(model)]) |> html.class("workspace"),
  ])
  |> html.id("gallery")
  |> html.attr("data-theme", theme)
}

// ARIA and the shared data selectors use lowercase tokens, not Gleam's True/False.
fn bool_attr(value: Bool) -> String {
  case value {
    True -> "true"
    False -> "false"
  }
}

fn poster(model: Model) -> Node(Msg) {
  let #(pattern, pattern_label) = pattern_details(model.pattern)
  let #(alignment, _) = alignment_details(model.alignment)
  let weight = case model.bold {
    True -> "700"
    False -> "400"
  }
  html.section([
    html.div([html.text(model.title)])
      |> html.id("caption")
      |> html.attr("data-align", alignment)
      |> html.attr(
        "style",
        "font-size:" <> int.to_string(model.size) <> "px;font-weight:" <> weight,
      ),
    html.div(list.repeat(html.span([]) |> html.class("bar"), model.count))
      |> html.id("bars")
      |> html.attr("data-pattern", pattern)
      |> html.attr("data-round", bool_attr(model.round))
      |> html.attr("aria-hidden", "true"),
    html.div([
      html.span([
        html.text(pattern_label <> " / " <> int.to_string(model.count)),
      ])
        |> html.id("spec"),
      html.span([html.text(model.ink.name <> "  " <> model.ink.hex)])
        |> html.id("ink"),
    ])
      |> html.class("legend"),
  ])
  |> html.id("poster")
  |> html.attr("aria-label", "海报预览")
  |> html.attr("style", "--ink:" <> model.ink.hex)
  |> html.attr("data-inverted", bool_attr(model.inverted))
}

fn editor(model: Model) -> Node(Msg) {
  let #(panel_key, _) = tab_details(model.tab)
  let contents = case model.tab {
    Controls -> controls(model)
    Colors -> colors(model)
    Typography -> typography(model)
  }
  html.section([
    html.nav(
      list.map([Controls, Colors, Typography], fn(tab) {
        let #(id, label) = tab_details(tab)
        choice(id, label, model.tab == tab, SelectTab(tab))
      }),
    )
      |> html.class("tabs")
      |> html.attr("aria-label", "示例分类"),
    html.div(contents) |> html.class("panel") |> html.key(panel_key),
  ])
  |> html.class("editor")
  |> html.attr("aria-label", "组件示例")
}

fn controls(model: Model) -> List(Node(Msg)) {
  let count = int.to_string(model.count)
  let percent = int.to_float(model.count * 100) /. int.to_float(max_count)
  let action = case model.expanded {
    True -> "收起"
    False -> "展开"
  }
  let advanced = case model.expanded {
    True -> [
      html.div([toggle("invert", "反转配色", model.inverted, ToggleInvert)])
      |> html.id("advanced"),
    ]
    False -> []
  }
  [
    segments(
      "图案",
      list.map([Wave, Steps, Peak], fn(pattern) {
        let #(id, label) = pattern_details(pattern)
        choice(id, label, model.pattern == pattern, SelectPattern(pattern))
      }),
    ),
    html.div([
      html.div([
        text_span("label", "条数"),
        html.div([
          available_button(
            "less",
            "−",
            ChangeCount(-4),
            model.count == min_count,
          )
            |> html.attr("aria-label", "减少条数"),
          html.span([html.text(count)]) |> html.id("count"),
          available_button(
            "more",
            "+",
            ChangeCount(4),
            model.count == max_count,
          )
            |> html.attr("aria-label", "增加条数"),
        ])
          |> html.class("stepper"),
      ])
        |> html.class("row"),
      html.div([
        html.div([])
        |> html.class("fill")
        |> html.attr("style", "width:" <> float.to_string(percent) <> "%"),
      ])
        |> html.id("progress")
        |> html.attr("role", "progressbar")
        |> html.attr("aria-label", "条数")
        |> html.attr("aria-valuenow", count)
        |> html.attr("aria-valuemin", "0")
        |> html.attr("aria-valuemax", int.to_string(max_count)),
    ])
      |> html.class("field"),
    toggle("round", "圆角端点", model.round, ToggleRound),
    button("options", [
      html.span([html.text("更多选项")]),
      text_span("action", action),
    ])
      |> html.class("row")
      |> html.aria_expanded(model.expanded)
      |> html.attr("aria-controls", "advanced")
      |> html.on_click(ToggleOptions),
    ..advanced
  ]
}

fn colors(model: Model) -> List(Node(Msg)) {
  let matching = matching_inks(model.query, model.reversed)
  let count = list.length(matching)
  let status = case model.scrolled {
    True -> " · 已滚动"
    False -> ""
  }
  let rows = case matching {
    [] -> [
      html.p([html.text("没有匹配的颜色，请更换关键词。")]) |> html.id("empty"),
    ]
    _ -> list.map(matching, fn(ink) { swatch(ink, model.ink == ink) })
  }
  [
    html.div([
      field_label("search", "按名称或色值筛选"),
      html.div([
        text_input("search", "颜色名称或十六进制色值", model.query, Search),
        available_button("clear", "清空", Search(""), model.query == "")
          |> html.class("secondary"),
      ])
        |> html.class("row"),
    ])
      |> html.class("field"),
    html.div([
      html.span([html.text("共 " <> int.to_string(count) <> " 色" <> status)])
        |> html.id("results"),
      available_button("reverse", "反转顺序", Reverse, count < 2)
        |> html.class("action"),
    ])
      |> html.class("row"),
    html.div(rows)
      |> html.id("palette")
      |> html.key("palette:" <> model.query)
      |> html.on_scroll(fn(payload) {
        case payload {
          view.ScrollPayload(scroll_top: top, ..) ->
            Some(PaletteScrolled(top >. 0.0))
          _ -> None
        }
      }),
  ]
}

fn matching_inks(query: String, reversed: Bool) -> List(Ink) {
  let query = query |> string.trim |> string.lowercase
  let matching = case query {
    "" -> inks
    _ ->
      list.filter(inks, fn(ink) {
        string.contains(string.lowercase(ink.name), query)
        || string.contains(string.lowercase(ink.hex), query)
      })
  }
  case reversed {
    True -> list.reverse(matching)
    False -> matching
  }
}

fn swatch(ink: Ink, selected: Bool) -> Node(Msg) {
  let picked = case selected {
    True -> [text_span("picked", "已选")]
    False -> []
  }
  let assert "#" <> digits = ink.hex
  button("ink-" <> digits, [
    html.span([])
      |> html.class("chip")
      |> html.attr("style", "background:" <> ink.hex),
    text_span("name", ink.name),
    text_span("hex", ink.hex),
    ..picked
  ])
  |> html.key(ink.hex)
  |> html.class("swatch")
  |> html.attr("aria-pressed", bool_attr(selected))
  |> html.on_click(SelectInk(ink))
}

fn typography(model: Model) -> List(Node(Msg)) {
  [
    html.div([
      field_label("title", "海报标题"),
      text_input("title", "输入标题", model.title, SetTitle),
    ])
      |> html.class("field"),
    segments(
      "字号",
      list.map([32, 48, 64], fn(size) {
        let size_text = int.to_string(size)
        choice(
          "size-" <> size_text,
          size_text <> " px",
          model.size == size,
          SetSize(size),
        )
      }),
    ),
    segments(
      "对齐方式",
      list.map([Left, Center, Right], fn(alignment) {
        let #(id, label) = alignment_details(alignment)
        choice(id, label, model.alignment == alignment, SetAlignment(alignment))
      }),
    ),
    toggle("bold", "粗体", model.bold, ToggleBold),
  ]
}

fn tab_details(tab: Tab) -> #(String, String) {
  case tab {
    Controls -> #("controls", "基础控件")
    Colors -> #("colors", "色彩列表")
    Typography -> #("type", "文字排版")
  }
}

fn pattern_details(pattern: Pattern) -> #(String, String) {
  case pattern {
    Wave -> #("wave", "波形")
    Steps -> #("steps", "阶梯")
    Peak -> #("peak", "山峰")
  }
}

fn alignment_details(alignment: Alignment) -> #(String, String) {
  case alignment {
    Left -> #("left", "左对齐")
    Center -> #("center", "居中")
    Right -> #("right", "右对齐")
  }
}

fn button(id: String, children: List(Node(Msg))) -> Node(Msg) {
  html.button(children) |> html.id(id) |> html.attr("type", "button")
}

fn text_button(id: String, label: String, msg: Msg) -> Node(Msg) {
  button(id, [html.text(label)]) |> html.on_click(msg)
}

fn available_button(
  id: String,
  label: String,
  msg: Msg,
  disabled: Bool,
) -> Node(Msg) {
  case disabled {
    True -> button(id, [html.text(label)]) |> html.attr("disabled", "")
    False -> text_button(id, label, msg)
  }
}

fn choice(id: String, label: String, selected: Bool, msg: Msg) -> Node(Msg) {
  text_button(id, label, msg)
  |> html.attr("aria-pressed", bool_attr(selected))
}

fn toggle(id: String, label: String, checked: Bool, msg: Msg) -> Node(Msg) {
  button(id, [
    html.span([html.text(label)]),
    html.span([html.span([]) |> html.class("knob")])
      |> html.class("track")
      |> html.attr("aria-hidden", "true"),
  ])
  |> html.class("toggle")
  |> html.attr("role", "switch")
  |> html.attr("aria-checked", bool_attr(checked))
  |> html.on_click(msg)
}

fn segments(label: String, buttons: List(Node(Msg))) -> Node(Msg) {
  html.div([
    html.div([html.text(label)]) |> html.class("label"),
    html.div(buttons)
      |> html.class("segments")
      |> html.attr("role", "group")
      |> html.attr("aria-label", label),
  ])
  |> html.class("field")
}

fn field_label(id: String, label: String) -> Node(Msg) {
  html.label([html.text(label)]) |> html.class("label") |> html.attr("for", id)
}

fn text_input(
  id: String,
  placeholder: String,
  value: String,
  on_input: fn(String) -> Msg,
) -> Node(Msg) {
  html.input()
  |> html.id(id)
  |> html.attr("type", "text")
  |> html.attr("placeholder", placeholder)
  |> html.attr("value", value)
  |> html.on_input(on_input)
}

fn text_span(class: String, text: String) -> Node(Msg) {
  html.span([html.text(text)]) |> html.class(class)
}

pub fn main() -> Nil {
  let gallery =
    component.simple(
      "Gallery",
      fn() { step.stay(initial) },
      fn(model, msg) { step.stay(update(model, msg)) },
      fn(_ctx, model) { render(model) },
    )
  ibex_blitz.start(gallery, Nil)
}
