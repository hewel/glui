import glui/effect.{type Effect}
import gleam/int
import gleam/list
import glui/style as s
import lui_theme
import glui/subscription
import glui
import glui/components as c
import glui/json

pub const window = #("Glui · 调试器", 1040, 720)

pub const permissions = ["filesystem", "clipboard"]

const file = "trace.json"

const per_page = 12

pub type Model {
  Model(
    application: String,
    nodes: List(json.Value),
    selected: json.Value,
    page: Int,
    timeline: List(json.Value),
    model: String,
    frame: Int,
    draft: String,
    importing: Bool,
    notice: String,
    narrow: Bool,
  )
}

pub type Msg {
  Load
  Clipboard
  File(Result(String, effect.Error))
  Pasted(Result(String, effect.Error))
  Edit(String)
  Toggle
  Import
  Inspect(json.Value)
  Page(Int)
  Resize(Int, Int)
}

pub fn init() -> #(Model, Effect(Msg)) {
  #(
    Model("", [], json.Null, 0, [], "", 0, "", False, "", False),
    effect.read_file(file, File),
  )
}

pub fn subscriptions(_model: Model) -> subscription.Subscription(Msg) {
  subscription.batch([
    subscription.file(file, fn(_) { Load }),
    subscription.resize(Resize),
    subscription.key("Ctrl+r", Load),
  ])
}

fn field(value: json.Value, key: String) -> String {
  case json.get(value, key) {
    Ok(json.String(text)) -> text
    Ok(json.Int(n)) -> int.to_string(n)
    _ -> ""
  }
}

fn show(model: Model, source: String) -> Model {
  case json.parse(source) {
    Ok(data) ->
      case
        json.get(data, "format"),
        json.get(data, "application"),
        json.get(data, "nodes"),
        json.get(data, "timeline"),
        json.get(data, "frame_us")
      {
        Ok(json.Int(1)),
          Ok(json.String(name)),
          Ok(json.Array([first, ..] as nodes)),
          Ok(json.Array(events)),
          Ok(json.Int(us))
        -> {
          case json.get(first, "kind"), json.get(first, "id") {
            Ok(json.String(_)), Ok(json.Int(_)) ->
              Model(
                ..model,
                application: name,
                nodes: nodes,
                selected: first,
                page: 0,
                timeline: list.reverse(events),
                model: field(data, "model"),
                frame: us,
                draft: "",
                importing: False,
                notice: "",
              )
            _, _ -> Model(..model, notice: "节点缺少类型或编号")
          }
        }
        _, _, _, _, _ -> Model(..model, notice: "需要 Glui 第一版调试快照")
      }
    Error("JSON exceeds the decoding budget") ->
      Model(..model, notice: "快照超出解析预算，请缩小检查范围")
    Error(_) -> Model(..model, notice: "无法解析 JSON，请检查快照是否完整")
  }
}

pub fn update(model: Model, msg: Msg) -> #(Model, Effect(Msg)) {
  case msg {
    Load -> #(model, effect.read_file(file, File))
    Clipboard -> #(model, effect.read_clipboard(Pasted))
    _ -> {
      let next = case msg {
        File(Ok(text)) if !model.importing -> show(model, text)
        File(Error(effect.NotFound)) ->
          Model(..model, notice: "尚未收到 trace.json")
        File(Error(_)) -> Model(..model, notice: "无法读取 trace.json")
        Pasted(Ok(text)) -> show(model, text)
        Pasted(Error(_)) -> Model(..model, notice: "无法读取系统剪贴板")
        Import -> show(model, model.draft)
        Toggle -> Model(..model, importing: !model.importing, notice: "")
        Edit(value) -> Model(..model, draft: value, notice: "")
        Inspect(node) -> Model(..model, selected: node)
        Page(page) -> Model(..model, page: page)
        Resize(w, _) -> Model(..model, narrow: w < 740)
        _ -> model
      }
      #(next, effect.none())
    }
  }
}

fn fill() {
  [s.basis_px(0), s.grow(), s.min_w(0)]
}

fn node_button(node: json.Value, selected: String) {
  let id = field(node, "id")
  let name = field(node, "name")
  let caption =
    "#"
    <> id
    <> "   "
    <> field(node, "kind")
    <> case name {
      "" -> ""
      _ -> "  ·  " <> name
    }
  c.button(
    "inspect-" <> id,
    caption,
    case selected == id {
      True -> c.Primary
      False -> c.Quiet
    },
    False,
    Inspect(node),
  )
  |> glui.style([s.h(9), s.w_percent(100), s.align_left(), s.clip()])
}

fn outline(model: Model) {
  let visible =
    model.nodes |> list.drop(model.page * per_page) |> list.take(per_page)
  let total = list.length(model.nodes)
  let selected = field(model.selected, "id")
  c.column([
    c.row([
      c.heading("节点树", 2) |> glui.style(fill()),
      c.label(int.to_string(total) <> " 个节点"),
    ]),
    c.column(list.map(visible, fn(n) { node_button(n, selected) }))
      |> glui.style([s.gap(0)]),
    c.row([
      c.button("back", "上一页", c.Quiet, model.page == 0, Page(model.page - 1)),
      c.text(
        int.to_string(model.page + 1)
        <> " / "
        <> int.to_string({ total + per_page - 1 } / per_page),
      ),
      c.button(
        "more",
        "下一页",
        c.Quiet,
        { model.page + 1 } * per_page >= total,
        Page(model.page + 1),
      ),
    ]),
  ])
  |> glui.style([
    s.w_px(326),
    s.max_w_percent(100),
    s.bg_token("panel"),
    s.border_px_token(1, "border_subtle"),
    s.rounded_px(8),
    s.corners_continuous(),
    s.p(4),
    s.clip(),
  ])
}

fn detail(title: String, value: String) {
  c.column([
    c.label(title),
    c.text(case value {
      "" -> "—"
      _ -> value
    })
      |> glui.style([s.text_wrap()]),
  ])
  |> glui.style([s.gap(1)])
}

fn details(model: Model) {
  let node = model.selected
  let parent = field(node, "parent")
  let events = case model.timeline {
    [] -> [c.label("尚无更新记录")]
    _ ->
      list.map(model.timeline, fn(item) {
        case item {
          json.String(line) -> c.text(line)
          _ -> c.text("—")
        }
      })
  }
  let panel =
    c.column([
      c.row([
        c.heading(field(node, "kind") <> "  #" <> field(node, "id"), 2)
          |> glui.style(fill()),
        c.label(case parent {
          "" -> "根节点"
          _ -> "父节点 #" <> parent
        }),
      ]),
      detail("位置及尺寸 · px", field(node, "bounds")),
      detail("计算样式", field(node, "style")),
      detail("源文件", field(node, "source")),
      c.divider(),
      detail("Model", model.model),
      c.divider(),
      c.heading("消息与副作用", 2),
      c.column(events),
    ])
    |> glui.style([
      s.gap(4),
      s.p(5),
      s.bg_token("panel"),
      s.border_px_token(1, "border_subtle"),
      s.rounded_px(10),
      s.corners_continuous(),
    ])
  case model.narrow {
    True -> panel
    False -> panel |> glui.style(fill())
  }
}

fn content(model: Model) {
  case model.importing, model.nodes {
    True, _ ->
      c.column([
        c.heading("导入调试快照", 2),
        c.textarea(
          "trace",
          "调试快照 JSON",
          model.draft,
          placeholder: "粘贴 glui inspect 的输出",
          disabled: False,
          invalid: model.notice != "",
          change: Edit,
          submit: Import,
        )
          |> glui.attr("font", "monospace")
          |> glui.style([s.h(64), s.bg(lui_theme.code_bg), s.rounded_px(8)]),
        c.row([
          c.button("parse", "查看快照", c.Primary, model.draft == "", Import),
          c.button("cancel", "取消", c.Quiet, False, Toggle),
        ]),
      ])
    False, [] ->
      c.column([
        c.heading("连接正在调试的应用", 2),
        c.text("运行 glui inspect，将输出的 JSON 粘贴到这里。"),
        c.row([
          c.button("paste", "从剪贴板导入", c.Primary, False, Clipboard),
          c.button("manual", "手动输入", c.Secondary, False, Toggle),
        ]),
        c.divider(),
        c.heading("自动更新", 2),
        c.text(
          "将 GLUI_TRACE_FILE 指向调试器数据目录下的 files/trace.json。在开发窗口按 F11 导出快照，本页会自动刷新。",
        )
          |> glui.style([s.text_wrap()]),
      ])
      |> glui.style([
        s.p(6),
        s.gap(5),
        s.bg_token("panel"),
        s.border_px_token(1, "border_subtle"),
        s.rounded_px(10),
        s.corners_continuous(),
      ])
    False, _ -> {
      let panes = [outline(model), details(model)]
      case model.narrow {
        True -> c.column(panes)
        False -> c.row(panes) |> glui.style([s.items_start(), s.gap(4)])
      }
    }
  }
}

pub fn view(model: Model) -> glui.Node(Msg) {
  let label = case model.application {
    "" -> "Glui"
    name -> name <> "   /   " <> int.to_string(model.frame) <> " µs"
  }
  let actions =
    c.row([
      c.button("refresh", "重新读取", c.Secondary, False, Load),
      c.button("import", "导入 JSON", c.Primary, model.importing, Toggle),
    ])
  let title =
    c.column([
      c.heading("界面调试器", 1),
      c.label(label)
        |> glui.attr("font", "monospace")
        |> glui.style([
          s.tabular_nums(),
          s.text_color(lui_theme.muted_dark),
        ]),
    ])
    |> glui.style([s.gap(1)])
  let header = case model.narrow {
    True -> c.column([title, actions])
    False -> c.row([title |> glui.style(fill()), actions])
  }
  c.column([
    header,
    ..case model.notice {
      "" -> [content(model)]
      _ -> [c.label(model.notice), content(model)]
    }
  ])
  |> glui.style([
    s.w_percent(100),
    s.h_percent(100),
    s.p(6),
    s.gap(4),
    s.scroll(),
    s.bg_token("surface"),
    s.text_token("text"),
  ])
  |> lui_theme.dark()
}
