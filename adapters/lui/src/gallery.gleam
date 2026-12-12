import gallery_inks.{type Ink}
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
    search_focus_request: Int,
    reversed: Bool,
    scrolled: Bool,
    title: String,
    size: Int,
    alignment: Alignment,
    bold: Bool,
    catalog_open: Bool,
  )
}

type Msg {
  SelectTab(Tab)
  ToggleTheme
  Reset
  SelectPattern(Pattern)
  ChangeCount(Int)
  SetRound(Bool)
  ToggleOptions
  ToggleInvert
  SelectInk(Ink)
  Search(String)
  ClearSearch
  Reverse
  PaletteScrolled(Bool)
  SetTitle(String)
  SetSize(Int)
  SetAlignment(Alignment)
  ToggleBold
  ToggleCatalog
}

const min_count = 4

const max_count = 32

const initial =
  Model(
    tab: Controls,
    dark: True,
    pattern: Wave,
    count: 20,
    round: True,
    expanded: False,
    inverted: False,
    ink: gallery_inks.default_ink,
    query: "",
    search_focus_request: 0,
    reversed: False,
    scrolled: False,
    title: "潮汐 Tides",
    size: 48,
    alignment: Left,
    bold: True,
    catalog_open: False,
  )

fn update(model: Model, msg: Msg) -> Model {
  case msg {
    SelectTab(tab) ->
      case tab == model.tab {
        True -> model
        False ->
          Model(..model, tab: tab, scrolled: False, search_focus_request: 0)
      }
    ToggleTheme -> Model(..model, dark: !model.dark)
    Reset -> initial
    SelectPattern(pattern) -> Model(..model, pattern: pattern)
    ChangeCount(delta) ->
      Model(
        ..model,
        count: int.clamp(model.count + delta, min_count, max_count),
      )
    SetRound(round) -> Model(..model, round: round)
    ToggleOptions -> Model(..model, expanded: !model.expanded)
    ToggleInvert -> Model(..model, inverted: !model.inverted)
    SelectInk(ink) -> Model(..model, ink: ink)
    Search(query) ->
      Model(
        ..model,
        query: query,
        scrolled: query == model.query && model.scrolled,
      )
    ClearSearch ->
      Model(
        ..model,
        query: "",
        scrolled: False,
        search_focus_request: model.search_focus_request + 1,
      )
    Reverse -> Model(..model, reversed: !model.reversed)
    PaletteScrolled(scrolled) -> Model(..model, scrolled: scrolled)
    SetTitle(title) -> Model(..model, title: title)
    SetSize(size) -> Model(..model, size: size)
    SetAlignment(alignment) -> Model(..model, alignment: alignment)
    ToggleBold -> Model(..model, bold: !model.bold)
    ToggleCatalog ->
      Model(
        ..model,
        catalog_open: !model.catalog_open,
        scrolled: False,
        search_focus_request: 0,
      )
  }
}

@external(javascript, "./gallery_ffi.mjs", "skin")
fn skin(part: String) -> String

@external(javascript, "./gallery_ffi.mjs", "barClass")
fn bar_class(pattern: String, index: Int) -> String

@external(javascript, "./gallery_ffi.mjs", "posterAttrs")
fn poster_attrs(hex: String) -> #(String, String)

@external(javascript, "./gallery_ffi.mjs", "chipAttrs")
fn chip_attrs(hex: String) -> #(String, String)

fn painted(node: Node(Msg), attrs: #(String, String)) -> Node(Msg) {
  node |> html.class(attrs.0) |> html.attr("style", attrs.1)
}

fn render(model: Model) -> Node(Msg) {
  let theme = case model.dark {
    True -> "dark"
    False -> "light"
  }
  let #(page, catalog_label) = case model.catalog_open {
    True -> #(
      html.section([])
        |> html.id("catalog")
        |> html.class(skin("catalog"))
        |> html.attr("gallery:examples", ""),
      "海报编辑器",
    )
    False -> #(
      html.div([poster(model), editor(model)]) |> html.class(skin("workspace")),
      "组件示例",
    )
  }
  let gallery =
    html.main([
      html.header([
        html.div([
          html.h1([html.text("Ibex Gallery")]) |> html.class(skin("heading")),
          text_span("engine", "Lui · UI SDK"),
        ])
          |> html.class(skin("brand")),
        html.div([
          text_button("catalog-toggle", catalog_label, ToggleCatalog)
            |> html.class(skin("changePage"))
            |> html.attr("ui:root", "button")
            |> html.aria_expanded(model.catalog_open),
          switch_button("theme", "深色模式", model.dark, ToggleTheme),
          text_button("reset", "全部重置", Reset)
            |> html.class(skin("reset"))
            |> html.attr("ui:root", "button"),
        ])
          |> html.class(skin("tools")),
      ])
        |> html.class(skin("top")),
      page,
    ])
    |> html.id("gallery")
    |> html.class(skin("root"))
    |> html.attr("data-theme", theme)
  case model.catalog_open {
    True -> gallery |> on_escape(ToggleCatalog)
    False -> gallery
  }
}

fn poster(model: Model) -> Node(Msg) {
  let #(pattern, pattern_label) = pattern_details(model.pattern)
  let #(alignment, _) = alignment_details(model.alignment)
  html.section([
    html.div([html.text(model.title)])
      |> html.id("caption")
      |> html.attr("data-align", alignment)
      |> html.class(skin("caption"))
      |> html.attr("data-size", int.to_string(model.size))
      |> ibex_blitz.data_bool("bold", model.bold),
    html.div(
      list.index_map(list.repeat(Nil, model.count), fn(_, index) {
        html.span([]) |> html.class(bar_class(pattern, index))
      }),
    )
      |> html.class(skin("bars"))
      |> html.id("bars")
      |> html.attr("data-pattern", pattern)
      |> ibex_blitz.data_bool("round", model.round)
      |> ibex_blitz.aria_bool("hidden", True),
    html.div([
      html.span([
        html.text(pattern_label <> " / " <> int.to_string(model.count)),
      ])
        |> html.id("spec"),
      html.span([html.text(model.ink.name <> "  " <> model.ink.hex)])
        |> html.id("ink"),
    ])
      |> html.class(skin("legend")),
  ])
  |> html.id("poster")
  |> html.attr("aria-label", "海报预览")
  |> painted(poster_attrs(model.ink.hex))
  |> ibex_blitz.data_bool("inverted", model.inverted)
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
        slot_button(id, label, "tab", id, SelectTab(tab))
      }),
    )
      |> html.class(skin("tabs"))
      |> html.attr("aria-label", "示例分类")
      |> html.attr("ui:slot", "list"),
    html.div(contents)
      |> html.class(skin("panel"))
      |> html.id("panel-" <> panel_key)
      |> html.key(panel_key)
      |> html.attr("ui:slot", "panel")
      |> html.attr("ui:value", panel_key),
  ])
  |> html.class(skin("editor"))
  |> html.attr("aria-label", "组件示例")
  |> html.attr("ui:root", "tabs")
  |> html.attr("ui:value", panel_key)
}

fn controls(model: Model) -> List(Node(Msg)) {
  let count = int.to_string(model.count)
  let action = case model.expanded {
    True -> "收起"
    False -> "展开"
  }
  let advanced = case model.expanded {
    True -> [
      html.div([
        switch_button("invert", "反转配色", model.inverted, ToggleInvert),
      ])
      |> html.id("advanced")
      |> html.class(skin("advanced"))
      |> html.attr("ui:slot", "panel"),
    ]
    False -> []
  }
  [
    segments(
      "图案",
      html.div(
        list.map([Wave, Steps, Peak], fn(pattern) {
          let #(id, label) = pattern_details(pattern)
          html.label([
            html.input()
              |> html.id(id)
              |> html.attr("type", "radio")
              |> html.class(skin("radio"))
              |> html.attr("name", "pattern")
              |> html.value(id)
              |> html.checked(model.pattern == pattern)
              |> html.on_checked(fn(_) { SelectPattern(pattern) }),
            html.span([html.text(label)]),
          ])
          |> html.class(skin("pattern"))
          |> ibex_blitz.data_bool("selected", model.pattern == pattern)
        }),
      )
        |> html.attr("role", "group"),
    ),
    html.div([
      html.div([
        text_span("countLabel", "条数"),
        html.div([
          available_button(
            "less",
            "−",
            ChangeCount(-4),
            model.count == min_count,
          )
            |> html.class(skin("step"))
            |> html.attr("aria-label", "减少条数"),
          html.span([html.text(count)])
            |> html.id("count")
            |> html.class(skin("count")),
          available_button(
            "more",
            "+",
            ChangeCount(4),
            model.count == max_count,
          )
            |> html.class(skin("step"))
            |> html.attr("aria-label", "增加条数"),
        ])
          |> html.class(skin("stepper")),
      ])
        |> html.class(skin("row")),
      html.div([
        html.div([])
        |> html.class(skin("fill"))
        |> html.attr("ui:slot", "indicator"),
      ])
        |> html.id("progress")
        |> html.class(skin("progress"))
        |> html.attr("aria-label", "条数")
        |> html.attr("ui:root", "progress")
        |> html.attr("ui:value", count)
        |> html.attr("ui:max", int.to_string(max_count)),
    ])
      |> html.class(skin("field")),
    html.label([
      html.span([html.text("圆角端点")]),
      html.input()
        |> html.id("round")
        |> html.class(skin("checkbox"))
        |> html.attr("type", "checkbox")
        |> html.checked(model.round)
        |> ibex_blitz.aria_bool("checked", model.round)
        |> html.on_checked(SetRound),
    ])
      |> html.class(skin("round")),
    html.div([
      button("options", [
        html.span([html.text("更多选项")]),
        text_span("action", action),
      ])
        |> html.class(skin("option"))
        |> html.attr("ui:slot", "trigger")
        |> html.on_click(ToggleOptions),
      ..advanced
    ])
      |> html.attr("ui:root", "collapsible")
      |> html.attr("ui:value", bool_token(model.expanded)),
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
      html.p([html.text("没有匹配的颜色，请更换关键词。")])
      |> html.id("empty")
      |> html.class(skin("empty")),
    ]
    _ -> list.map(matching, fn(ink) { swatch(ink, model.ink == ink) })
  }
  [
    html.div([
      field_label("search", "按名称或色值筛选"),
      html.div([
        search_input(model),
        available_button("clear", "清空", ClearSearch, model.query == "")
          |> html.class(skin("clear")),
      ])
        |> html.class(skin("row")),
    ])
      |> html.class(skin("field")),
    html.div([
      html.span([html.text("共 " <> int.to_string(count) <> " 色" <> status)])
        |> html.id("results")
        |> html.class(skin("muted")),
      text_button("reverse", "反转顺序", Reverse)
        |> html.class(skin("reverse"))
        |> html.attr("ui:root", "toggle")
        |> html.attr("ui:value", bool_token(model.reversed))
        |> html.attr("ui:disabled", bool_token(count < 2)),
    ])
      |> html.class(skin("row")),
    html.div(rows)
      |> html.id("palette")
      |> html.class(skin("palette"))
      |> html.key("palette")
      |> html.attr("blitz:scroll-reset", model.query)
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
  let query = query |> string.trim |> string.uppercase
  let matching = case query {
    "" -> gallery_inks.inks
    _ ->
      list.filter(gallery_inks.inks, fn(ink) {
        string.contains(string.uppercase(ink.name), query)
        || string.contains(ink.hex, query)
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
      |> painted(chip_attrs(ink.hex)),
    text_span("name", ink.name),
    text_span("hex", ink.hex),
    ..picked
  ])
  |> html.key(ink.hex)
  |> html.class(skin("swatch"))
  |> ibex_blitz.aria_bool("pressed", selected)
  |> html.on_click(SelectInk(ink))
}

fn typography(model: Model) -> List(Node(Msg)) {
  let #(alignment_id, _) = alignment_details(model.alignment)
  [
    html.div([
      field_label("title", "海报标题"),
      text_input("title", "输入标题", model.title, SetTitle),
    ])
      |> html.class(skin("field")),
    segments(
      "字号",
      segmented_control(
        int.to_string(model.size),
        list.map([32, 48, 64], fn(size) {
          let size_text = int.to_string(size)
          slot_button(
            "size-" <> size_text,
            size_text <> " px",
            "item",
            size_text,
            SetSize(size),
          )
        }),
      ),
    ),
    segments(
      "对齐方式",
      segmented_control(
        alignment_id,
        list.map([Left, Center, Right], fn(alignment) {
          let #(id, label) = alignment_details(alignment)
          slot_button(id, label, "item", id, SetAlignment(alignment))
        }),
      ),
    ),
    switch_button("bold", "粗体", model.bold, ToggleBold),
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
    True -> button(id, [html.text(label)]) |> html.disabled(True)
    False -> text_button(id, label, msg)
  }
}

fn slot_button(
  id: String,
  label: String,
  slot: String,
  value: String,
  msg: Msg,
) -> Node(Msg) {
  text_button(id, label, msg)
  |> html.class(skin(slot))
  |> html.attr("ui:slot", slot)
  |> html.attr("ui:value", value)
}

fn switch_button(
  id: String,
  label: String,
  checked: Bool,
  msg: Msg,
) -> Node(Msg) {
  button(id, [
    html.span([html.text(label)]),
    html.span([
      html.span([])
      |> html.class(
        skin(case checked {
          True -> "knobOn"
          False -> "knob"
        }),
      )
      |> html.attr("ui:slot", "thumb"),
    ])
      |> html.class(
        skin(case checked {
          True -> "trackOn"
          False -> "track"
        }),
      )
      |> ibex_blitz.aria_bool("hidden", True),
  ])
  |> html.class(
    skin(case id {
      "bold" -> "option"
      _ -> "toggle"
    }),
  )
  |> html.attr("ui:root", "switch")
  |> html.attr("ui:value", bool_token(checked))
  |> html.on_click(msg)
}

fn bool_token(value: Bool) -> String {
  case value {
    True -> "true"
    False -> "false"
  }
}

fn segmented_control(value: String, items: List(Node(Msg))) -> Node(Msg) {
  html.div(items)
  |> html.attr("ui:root", "segmented-control")
  |> html.attr("ui:value", value)
}

fn segments(label: String, group: Node(Msg)) -> Node(Msg) {
  html.div([
    html.div([html.text(label)]) |> html.class(skin("label")),
    group |> html.class(skin("segments")) |> html.attr("aria-label", label),
  ])
  |> html.class(skin("field"))
}

fn field_label(id: String, label: String) -> Node(Msg) {
  html.label([html.text(label)])
  |> html.class(skin("label"))
  |> html.attr("for", id)
}

fn search_input(model: Model) -> Node(Msg) {
  let input = text_input("search", "颜色名称或十六进制色值", model.query, Search)
  let input = case model.query {
    "" -> input
    _ -> input |> on_escape(Search(""))
  }
  case model.search_focus_request {
    0 -> input
    request -> html.attr(input, "blitz:focus", int.to_string(request))
  }
}

fn on_escape(node: Node(Msg), msg: Msg) -> Node(Msg) {
  let options =
    view.EventOptions(
      ..view.default_event_options(),
      prevent_default: view.PreventOnHandled,
    )
  node
  |> view.with_event(
    view.on("keydown", options, fn(payload) {
      case payload {
        view.KeyPayload(key: "Escape", is_composing: False, ..) -> Some(msg)
        _ -> None
      }
    }),
  )
}

fn text_input(
  id: String,
  placeholder: String,
  value: String,
  on_input: fn(String) -> Msg,
) -> Node(Msg) {
  html.input()
  |> html.id(id)
  |> html.class(
    skin(case id {
      "search" -> "search"
      _ -> "input"
    }),
  )
  |> html.attr("type", "text")
  |> html.attr("placeholder", placeholder)
  |> html.value(value)
  |> html.on_input(on_input)
}

fn text_span(class: String, text: String) -> Node(Msg) {
  html.span([html.text(text)]) |> html.class(skin(class))
}

@external(javascript, "./gallery_ffi.mjs", "start")
fn start(gallery: component.Component(Nil, Model, Msg, Nil)) -> Nil

pub fn main() -> Nil {
  let gallery =
    component.simple(
      "Gallery",
      fn() { step.stay(Model(..initial, catalog_open: True)) },
      fn(model, msg) { step.stay(update(model, msg)) },
      fn(_ctx, model) { render(model) },
    )
  start(gallery)
}
