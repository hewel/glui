import glui/effect.{type Effect}
import gleam/int
import gleam/list
import gleam/string
import glui/style as s
import lui_theme
import glui/subscription
import glui
import glui/components as c

pub const window = #("随手记", 744, 540)

const file = "notes.txt"

pub type Status {
  Loading
  Clean
  Dirty
  Saving
  ReadFailed
  WriteFailed
}

pub type Model {
  Model(
    text: String,
    status: Status,
    dark: Bool,
    revision: Int,
    too_large: Bool,
  )
}

pub type Msg {
  Loaded(Result(String, effect.Error))
  Edit(String)
  Save
  Saved(Int, Result(Nil, effect.Error))
  Retry
  Theme(Bool)
}

pub fn init() -> #(Model, Effect(Msg)) {
  #(Model("", Loading, False, 0, False), effect.read_file(file, Loaded))
}

pub fn subscriptions(_model: Model) -> subscription.Subscription(Msg) {
  subscription.batch([
    subscription.key("Ctrl+s", Save),
    subscription.close(Save),
  ])
}

pub fn update(model: Model, msg: Msg) -> #(Model, Effect(Msg)) {
  case msg {
    Loaded(result) ->
      case result {
        Ok(text) ->
          case string.code_unit_size(text) <= 131_072 {
            True -> #(
              Model(..model, text: text, status: Clean, too_large: False),
              effect.focus("note"),
            )
            False -> #(
              Model(..model, status: ReadFailed, too_large: True),
              effect.none(),
            )
          }
        Error(effect.NotFound) -> #(
          Model(..model, status: Clean),
          effect.focus("note"),
        )
        Error(_) -> #(Model(..model, status: ReadFailed), effect.none())
      }
    Retry -> init()
    Edit(text) ->
      case string.code_unit_size(text) <= 131_072 {
        True -> #(
          Model(
            ..model,
            text: text,
            status: Dirty,
            revision: model.revision + 1,
            too_large: False,
          ),
          effect.none(),
        )
        False -> #(Model(..model, too_large: True), effect.none())
      }
    Save ->
      case model.status {
        Dirty | WriteFailed -> {
          let revision = model.revision
          #(
            Model(..model, status: Saving),
            effect.write_file(file, model.text, fn(result) {
              Saved(revision, result)
            }),
          )
        }
        _ -> #(model, effect.none())
      }
    Saved(revision, result) ->
      case revision == model.revision, result {
        True, Ok(_) -> #(Model(..model, status: Clean), effect.none())
        True, Error(_) -> #(Model(..model, status: WriteFailed), effect.none())
        False, _ -> #(model, effect.none())
      }
    Theme(dark) -> #(Model(..model, dark: dark), effect.none())
  }
}

fn status(state: Status) -> String {
  case state {
    Loading -> "正在打开…"
    Clean -> "无未保存的更改"
    Dirty -> "尚未保存"
    Saving -> "正在保存…"
    ReadFailed -> "无法打开 notes.txt，请检查读取权限"
    WriteFailed -> "写入失败，内容仍保留在此窗口"
  }
}

fn counts(text: String) -> String {
  int.to_string(list.length(string.split(text, "\n")))
  <> " 行 · "
  <> int.to_string(string.length(text))
  <> " 个字符"
}

pub fn view(model: Model) -> glui.Node(Msg) {
  glui.column([
    c.row([
      c.heading("随手记", 2),
      c.spacer(),
      c.switch("dark", "深色", model.dark, False, Theme),
      case model.status {
        ReadFailed -> c.button("retry", "重新打开", c.Primary, False, Retry)
        WriteFailed ->
          c.row([
            c.button("discard", "放弃更改", c.Quiet, False, Retry),
            c.button("save", "重试保存", c.Primary, False, Save),
          ])
        _ ->
          c.button("save", "保存  Ctrl+S", c.Primary, model.status != Dirty, Save)
      },
    ])
      |> glui.style([s.w_percent(100), s.items_center()]),
    c.textarea(
      "note",
      "笔记正文",
      model.text,
      placeholder: "在这里记录想法…",
      disabled: model.status == Loading || model.status == ReadFailed,
      invalid: False,
      change: Edit,
      submit: Save,
    )
      |> glui.style([
        s.grow(),
        s.shrink(),
        s.p(5),
        s.text_px(16),
        s.line_height(150),
        s.rounded_px(8),
        s.corners_continuous(),
        s.bg_token("elevated"),
      ]),
    glui.row([
      c.text(case model.too_large {
        True -> "笔记最大 128 KiB，未载入超限内容"
        False -> status(model.status)
      })
        |> glui.role("status")
        |> glui.prevent_close(
          model.status == Dirty
          || model.status == Saving
          || model.status == WriteFailed,
        ),
      c.muted(counts(model.text)) |> glui.style([s.tabular_nums()]),
    ])
      |> glui.style([s.w_percent(100), s.between(), s.wrap()]),
  ])
  |> glui.style([
    s.p(6),
    s.gap(4),
    s.bg_token("surface"),
    s.text_token("text"),
    s.stretch(),
  ])
  |> glui.style(lui_theme.palette(model.dark))
}
