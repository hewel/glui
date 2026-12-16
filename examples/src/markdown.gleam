//// A file-backed Markdown editor with an inert CommonMark preview and a local
//// draft that can be reopened after interruption.

import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import glui
import glui/effect.{type Effect}
import glui/json
import glui/markdown
import glui/style as s
import glui/subscription
import glui_shadcn/alert
import glui_shadcn/badge
import glui_shadcn/button
import glui_shadcn/card
import glui_shadcn/input
import glui_shadcn/label
import glui_shadcn/layout
import glui_shadcn/markdown as render
import glui_shadcn/scroll_area
import glui_shadcn/textarea
import glui_shadcn/tokens as t
import glui_shadcn/typography
import lui_theme

/// Initial writing workbench window.
pub const window = #("Markdown 编辑器", 1120, 750)

/// The editor only needs its app-local files and draft storage.
pub const permissions = ["filesystem"]

const checkpoint_key = "markdown-draft-v1"

const checkpoint_timer = "markdown/checkpoint-timer"

const preview_timer = "markdown/preview-timer"

const preview_task = "markdown/preview-task"

const source_limit = 131_072

const sample =
  "# 项目纪要\n\n在左侧编辑 **Markdown**，右侧会同步更新。\n\n## 待办\n\n- [x] 写下讨论主题\n- [ ] 补充下一步安排\n\n> 预览不会加载远程图片或执行 HTML。\n\n```gleam\nlet next = \"确认时间\"\n```\n"

type Action {
  StartNew
  OpenPath(String)
}

type FilePhase {
  Booting
  Idle
  Opening(path: String, reopening: Bool)
  Checking(path: String)
  Writing
  Discard(Action)
  Overwrite(path: String)
}

type Checkpoint {
  Stored
  Due
  Storing
  Failed
}

type PreviewStatus {
  Updating
  Rendered
  RenderFailed
}

/// Source, file transaction and recovery state for the currently open document.
pub opaque type Model {
  Model(
    source: String,
    saved_source: Option(String),
    path: String,
    target: String,
    phase: FilePhase,
    notice: String,
    too_large: Bool,
    revision: Int,
    checkpoint: Checkpoint,
    checkpoint_revision: Int,
    show_preview: Bool,
    preview: Option(List(glui.Node(Msg))),
    preview_status: PreviewStatus,
  )
}

/// Editor actions and revision-tagged asynchronous results.
pub opaque type Msg {
  Booted(Result(String, effect.Error))
  TargetChanged(String)
  Edited(String)
  New
  Open
  OpenShortcut
  Opened(Result(String, effect.Error))
  Save
  DestinationChecked(Result(String, effect.Error))
  Written(String, String, Result(Nil, effect.Error))
  Confirm
  Dismiss
  Parse(Int)
  Parsed(Int, Result(markdown.Document, markdown.ParseError))
  TogglePreview
  Flush
  Checkpointed(Int, Result(Nil, effect.Error))
  Ignore
}

/// Loads the durable draft or opens the most recently saved Markdown document.
pub fn init() -> #(Model, Effect(Msg)) {
  #(
    Model(
      "",
      Some(""),
      "",
      "",
      Booting,
      "",
      False,
      0,
      Stored,
      0,
      True,
      None,
      Updating,
    ),
    effect.read(checkpoint_key, Booted),
  )
}

/// Flushes pending edits before closing. A failed draft write leaves the
/// window open so the user can retry or save the document.
pub fn subscriptions(_model: Model) -> subscription.Subscription(Msg) {
  subscription.close(Flush)
}

/// Applies document edits and serializes file actions. Async preview results
/// are accepted only for the current document revision.
pub fn update(model: Model, msg: Msg) -> #(Model, Effect(Msg)) {
  case msg {
    Booted(result) -> restore(model, result)
    TargetChanged(path) ->
      case can_address_file(model.phase) {
        True -> unchanged(Model(..model, target: path, notice: ""))
        False -> unchanged(model)
      }
    Edited(text) -> edit(model, text)
    New -> begin(model, StartNew)
    Open -> open(model, True)
    OpenShortcut -> open(model, False)
    Opened(result) -> finish_open(model, result)
    Save -> save(model)
    DestinationChecked(result) -> finish_check(model, result)
    Written(path, source, result) -> finish_write(model, path, source, result)
    Confirm ->
      case model.phase {
        Overwrite(path) -> write_document(model, path)
        Discard(action) -> perform(model, action)
        _ -> unchanged(model)
      }
    Dismiss ->
      case model.phase {
        Discard(_) | Overwrite(_) -> #(
          Model(..model, phase: Idle),
          effect.focus("source"),
        )
        _ -> unchanged(model)
      }
    TogglePreview -> toggle_preview(model)
    Parse(revision) ->
      case revision == model.revision && model.show_preview {
        True -> #(model, parse_document(model))
        False -> unchanged(model)
      }
    Parsed(revision, result) ->
      case revision == model.revision && model.show_preview {
        True ->
          case result {
            Ok(document) ->
              unchanged(
                Model(
                  ..model,
                  preview: Some(preview_nodes(document)),
                  preview_status: Rendered,
                ),
              )
            Error(_) ->
              unchanged(
                Model(..model, preview: None, preview_status: RenderFailed),
              )
          }
        False -> unchanged(model)
      }
    Flush -> flush(model)
    Checkpointed(revision, result) ->
      case revision == model.checkpoint_revision {
        True ->
          unchanged(
            Model(..model, checkpoint: case result {
              Ok(_) -> Stored
              Error(_) -> Failed
            }),
          )
        False -> unchanged(model)
      }
    Ignore -> unchanged(model)
  }
}

fn unchanged(model: Model) -> #(Model, Effect(Msg)) {
  #(model, effect.none())
}

fn restore(
  model: Model,
  result: Result(String, effect.Error),
) -> #(Model, Effect(Msg)) {
  case result {
    Ok(data) ->
      case decode_checkpoint(data) {
        Ok(#(path, True, text)) ->
          replace(model, path, text, None, "已恢复未保存的草稿。", False)
        Ok(#("", False, text)) ->
          replace(model, "", text, Some(text), "", False)
        Ok(#(path, False, _)) -> read_document(model, path, True)
        Error(_) ->
          replace(model, "", sample, Some(sample), "无法读取上次的草稿。现有文件未受影响。", False)
      }
    Error(effect.NotFound) ->
      replace(model, "", sample, Some(sample), "", False)
    Error(_) ->
      replace(model, "", sample, Some(sample), "无法访问草稿存储。请检查权限。", False)
  }
}

fn decode_checkpoint(data: String) -> Result(#(String, Bool, String), Nil) {
  case json.parse(data) {
    Ok(json.Array([
      json.Int(1),
      json.String(path),
      json.Bool(dirty),
      json.String(text),
    ])) ->
      case string.code_unit_size(text) <= source_limit {
        True -> Ok(#(path, dirty, text))
        False -> Error(Nil)
      }
    _ -> Error(Nil)
  }
}

fn dirty(model: Model) -> Bool {
  model.saved_source != Some(model.source)
}

fn can_edit(phase: FilePhase) -> Bool {
  case phase {
    Booting | Opening(_, _) -> False
    _ -> True
  }
}

fn can_address_file(phase: FilePhase) -> Bool {
  phase == Idle
}

fn edit(model: Model, text: String) -> #(Model, Effect(Msg)) {
  case
    can_edit(model.phase),
    string.code_unit_size(text) <= source_limit,
    text == model.source
  {
    False, _, _ -> unchanged(model)
    True, False, _ -> unchanged(Model(..model, too_large: True))
    True, True, True -> unchanged(Model(..model, too_large: False))
    True, True, False -> {
      let model =
        checkpoint_due(
          Model(
            ..model,
            source: text,
            too_large: False,
            notice: "",
            revision: model.revision + 1,
            preview_status: Updating,
          ),
        )
      #(
        model,
        effect.batch([
          effect.named(checkpoint_timer, effect.after(300, Flush)),
          case model.show_preview {
            True ->
              effect.named(
                preview_timer,
                effect.after(120, Parse(model.revision)),
              )
            False -> effect.none()
          },
        ]),
      )
    }
  }
}

fn open(model: Model, enter: Bool) -> #(Model, Effect(Msg)) {
  let target = string.trim(model.target)
  case can_address_file(model.phase) {
    False -> unchanged(model)
    True ->
      case target == "" || { !enter && target == model.path } {
        True -> #(
          Model(..model, notice: "输入工作区内的相对路径，按 Enter 打开。"),
          effect.focus("file-path"),
        )
        False -> begin(model, OpenPath(target))
      }
  }
}

fn begin(model: Model, action: Action) -> #(Model, Effect(Msg)) {
  case can_address_file(model.phase), dirty(model) {
    False, _ -> unchanged(model)
    True, True -> #(
      Model(..model, phase: Discard(action)),
      effect.focus("file-dismiss"),
    )
    True, False -> perform(model, action)
  }
}

fn perform(model: Model, action: Action) -> #(Model, Effect(Msg)) {
  case action {
    StartNew -> replace(model, "", "", Some(""), "已新建文档。", True)
    OpenPath(path) -> read_document(model, path, False)
  }
}

fn read_document(
  model: Model,
  path: String,
  reopening: Bool,
) -> #(Model, Effect(Msg)) {
  #(
    Model(..model, phase: Opening(path, reopening), notice: ""),
    effect.read_file(path, Opened),
  )
}

fn finish_open(
  model: Model,
  result: Result(String, effect.Error),
) -> #(Model, Effect(Msg)) {
  case model.phase {
    Opening(path, reopening) ->
      case result {
        Ok(text) ->
          case string.code_unit_size(text) <= source_limit {
            True -> replace(model, path, text, Some(text), "已打开文件。", !reopening)
            False -> open_failed(model, reopening, "文件超过 128 KiB，未载入正文。")
          }
        Error(error) ->
          open_failed(model, reopening, "无法打开文件。" <> file_help(error))
      }
    _ -> unchanged(model)
  }
}

fn open_failed(
  model: Model,
  reopening: Bool,
  notice: String,
) -> #(Model, Effect(Msg)) {
  case reopening {
    True -> replace(model, "", sample, Some(sample), notice, False)
    False -> #(
      Model(..model, phase: Idle, notice: notice),
      effect.focus("file-path"),
    )
  }
}

fn replace(
  model: Model,
  path: String,
  text: String,
  saved: Option(String),
  notice: String,
  remember: Bool,
) -> #(Model, Effect(Msg)) {
  let model =
    Model(
      ..model,
      source: text,
      saved_source: saved,
      path: path,
      target: path,
      phase: Idle,
      notice: notice,
      too_large: False,
      revision: model.revision + 1,
      preview: None,
      preview_status: Updating,
    )
  let #(model, checkpoint) = case remember {
    True -> model |> checkpoint_due |> flush
    False -> unchanged(model)
  }
  #(
    model,
    effect.batch([
      effect.cancel(preview_timer),
      effect.focus("source"),
      checkpoint,
      case model.show_preview {
        True -> parse_document(model)
        False -> effect.none()
      },
    ]),
  )
}

fn save(model: Model) -> #(Model, Effect(Msg)) {
  let target = string.trim(model.target)
  case model.phase, target {
    Idle, "" -> #(
      Model(..model, notice: "请先输入相对保存路径，例如 notes.md。"),
      effect.focus("file-path"),
    )
    Idle, path if path == model.path -> write_document(model, path)
    Idle, path -> #(
      Model(..model, phase: Checking(path), notice: ""),
      effect.read_file(path, DestinationChecked),
    )
    _, _ -> unchanged(model)
  }
}

fn finish_check(
  model: Model,
  result: Result(String, effect.Error),
) -> #(Model, Effect(Msg)) {
  case model.phase {
    Checking(path) ->
      case result {
        Error(effect.NotFound) -> write_document(model, path)
        Ok(_) -> #(
          Model(..model, phase: Overwrite(path)),
          effect.focus("file-dismiss"),
        )
        Error(error) -> #(
          Model(..model, phase: Idle, notice: "无法检查保存路径。" <> file_help(error)),
          effect.focus("file-path"),
        )
      }
    _ -> unchanged(model)
  }
}

fn write_document(model: Model, path: String) -> #(Model, Effect(Msg)) {
  let source = model.source
  #(
    Model(..model, phase: Writing, notice: ""),
    effect.write_file(path, source, fn(result) { Written(path, source, result) }),
  )
}

fn finish_write(
  model: Model,
  path: String,
  source: String,
  result: Result(Nil, effect.Error),
) -> #(Model, Effect(Msg)) {
  case result {
    Ok(_) ->
      Model(
        ..model,
        path: path,
        target: path,
        phase: Idle,
        saved_source: Some(source),
        notice: "文件已保存。",
      )
      |> checkpoint_due
      |> flush
    Error(error) ->
      unchanged(
        Model(
          ..model,
          phase: Idle,
          notice: "无法保存文件，编辑内容仍在。" <> file_help(error),
        ),
      )
  }
}

fn file_help(error: effect.Error) -> String {
  case error {
    effect.NotFound -> "找不到指定路径。"
    effect.InvalidPath -> "请填写工作区内的相对路径，不能使用绝对路径或上级目录。"
    effect.PermissionDenied -> "请检查工作区的文件权限。"
    _ -> "请检查文件和工作区是否可用，然后重试。"
  }
}

fn checkpoint_due(model: Model) -> Model {
  Model(
    ..model,
    checkpoint: Due,
    checkpoint_revision: model.checkpoint_revision + 1,
  )
}

fn flush(model: Model) -> #(Model, Effect(Msg)) {
  case model.checkpoint {
    Stored | Storing -> unchanged(model)
    Due | Failed -> {
      let revision = model.checkpoint_revision
      let dirty = dirty(model)
      let checkpoint =
        json.encode(
          json.Array([
            json.Int(1),
            json.String(model.path),
            json.Bool(dirty),
            json.String(case dirty || model.path == "" {
              True -> model.source
              False -> ""
            }),
          ]),
        )
      #(
        Model(..model, checkpoint: Storing),
        effect.batch([
          effect.cancel(checkpoint_timer),
          effect.persist(checkpoint_key, checkpoint, fn(result) {
            Checkpointed(revision, result)
          }),
        ]),
      )
    }
  }
}

fn parse_document(model: Model) -> Effect(Msg) {
  let revision = model.revision
  effect.named(
    preview_task,
    markdown.parse(model.source, fn(result) { Parsed(revision, result) }),
  )
}

fn preview_nodes(document: markdown.Document) -> List(glui.Node(Msg)) {
  case document {
    markdown.Document([]) -> [muted("文档为空。在左侧输入 Markdown 开始。")]
    _ -> [render.view(document)]
  }
}

fn toggle_preview(model: Model) -> #(Model, Effect(Msg)) {
  case model.show_preview {
    True -> #(
      Model(..model, show_preview: False),
      effect.batch([effect.cancel(preview_timer), effect.cancel(preview_task)]),
    )
    False -> #(
      Model(..model, show_preview: True, preview_status: Updating),
      parse_document(model),
    )
  }
}

/// Renders the file controls, source editor and optional live preview. The
/// preview stays keyboard-scrollable independently of the source editor.
pub fn view(model: Model) -> glui.Node(Msg) {
  let panes = case model.show_preview {
    True -> [editor(model), preview_pane(model)]
    False -> [editor(model)]
  }
  layout.column([
    title_bar(model),
    file_bar(model),
    ..list.append(confirmation(model.phase), [
      layout.row(panes)
        |> glui.style([
          s.w_percent(100),
          s.stretch(),
          s.gap(5),
          s.at_max_width(760, [s.flex_column()]),
        ]),
      footer(model),
    ])
  ])
  |> glui.listen("key_down", True, fn(key) { shortcut(model.phase, key) })
  |> glui.style([
    s.p(6),
    s.gap(4),
    s.w_percent(100),
    s.h_percent(100),
    s.scroll(),
    s.stretch(),
    t.bg(t.Background),
    t.text(t.Foreground),
  ])
  |> lui_theme.dark()
}

fn shortcut(phase: FilePhase, key: String) -> #(Msg, Bool) {
  case key {
    "Ctrl+s" | "Meta+s" -> #(Save, True)
    "Ctrl+o" | "Meta+o" -> #(OpenShortcut, True)
    "Ctrl+n" | "Meta+n" -> #(New, True)
    "Ctrl+Shift+p" | "Shift+Meta+p" -> #(TogglePreview, True)
    "Escape" -> #(Dismiss, case phase {
      Discard(_) | Overwrite(_) -> True
      _ -> False
    })
    _ -> #(Ignore, False)
  }
}

fn action_button(id, text, variant, disabled, msg) {
  button.button_with(
    button.Config(id, variant, button.DefaultSize(t.Md), disabled, msg, [
      glui.text(text),
    ]),
    button.styles(),
  )
}

fn notice(variant, title, help) {
  alert.simple(variant, title, help)
  |> glui.label(title)
  |> glui.attr("description", help)
}

fn title_bar(model: Model) -> glui.Node(Msg) {
  layout.row([
    layout.column([
      typography.heading(1, "Markdown 编辑器"),
      muted(case model.path {
        "" -> "未命名文档"
        path -> path
      }),
    ])
      |> glui.style([s.gap(1), s.grow(), s.min_w(0)]),
    action_button(
      "preview-toggle",
      case model.show_preview {
        True -> "隐藏预览"
        False -> "显示预览"
      },
      button.Secondary,
      False,
      TogglePreview,
    ),
  ])
  |> glui.style([s.between(), s.items_center(), s.gap(3), s.wrap()])
}

fn file_bar(model: Model) -> glui.Node(Msg) {
  let disabled = !can_address_file(model.phase)
  layout.column([
    label.label("工作区文件"),
    layout.row([
      input.input_with(
        input.Config(
          ..input.config("file-path", "相对文件路径", model.target, TargetChanged),
          placeholder: "相对路径，例如 notes.md",
          disabled: disabled,
          on_submit: Some(Open),
        ),
        input.styles(),
      )
        |> glui.style([s.grow(), s.basis_px(190), s.min_w(35)]),
      action_button("new", "新建", button.Secondary, disabled, New),
      action_button("open", "打开", button.Secondary, disabled, Open),
      action_button("save", "保存", button.Default, disabled, Save),
    ])
      |> glui.style([s.w_percent(100), s.items_center(), s.gap(2), s.wrap()]),
  ])
  |> glui.style([s.gap(1)])
}

fn confirmation(phase: FilePhase) -> List(glui.Node(Msg)) {
  let decision = case phase {
    Discard(StartNew) ->
      Some(#("放弃当前更改？", "新建文档会替换当前草稿。若要保留，请先取消并保存。", "放弃并新建"))
    Discard(OpenPath(_)) ->
      Some(#("放弃当前更改？", "成功打开文件后，当前草稿将被替换。若要保留，请先取消并保存。", "放弃并打开"))
    Overwrite(_) -> Some(#("覆盖已有文件？", "此路径下已有文件。覆盖将替换文件内容。", "覆盖并保存"))
    _ -> None
  }
  case decision {
    None -> []
    Some(#(title, help, action)) -> [
      layout.column([
        notice(alert.Warning, title, help),
        button.button_group([
          action_button(
            "file-dismiss",
            "返回编辑",
            button.Secondary,
            False,
            Dismiss,
          ),
          action_button("file-confirm", action, button.Default, False, Confirm),
        ])
          |> glui.label("文件确认"),
      ])
      |> glui.style([s.gap(2), s.p(2), s.stretch()]),
    ]
  }
}

fn editor(model: Model) -> glui.Node(Msg) {
  card.card([
    typography.heading(2, "源文本"),
    textarea.textarea_with(
      textarea.Config(
        ..textarea.config("source", "Markdown 源文本", model.source, Edited),
        placeholder: "输入 Markdown…",
        disabled: !can_edit(model.phase),
        invalid: model.too_large,
        on_submit: Some(Ignore),
      ),
      textarea.styles(),
    )
      |> glui.attr("font", "monospace")
      |> glui.style([
        s.h(105),
        s.p(3),
        s.line_height(150),
        s.at_max_width(760, [s.h(66)]),
      ]),
  ])
  |> glui.style(pane_style())
}

fn preview_pane(model: Model) -> glui.Node(Msg) {
  let items = case model.preview_status, model.preview {
    RenderFailed, _ -> [
      notice(alert.Warning, "无法生成预览", "文档仍可编辑。请减少 Markdown 的元素数量或嵌套层级后重试。"),
    ]
    _, Some(rendered) -> rendered
    _, None -> [muted("正在生成预览…")]
  }
  card.card([
    layout.row([
      typography.heading(2, "预览"),
      case model.preview_status {
        Updating -> badge.badge_with(badge.Secondary, "更新中", badge.styles())
        Rendered -> badge.badge_with(badge.Success, "实时", badge.styles())
        RenderFailed -> badge.badge_with(badge.Warning, "不可用", badge.styles())
      },
    ])
      |> glui.style([s.between(), s.items_center()]),
    scroll_area.scroll_area("preview", items)
      |> glui.role("region")
      |> glui.label("Markdown 预览")
      |> glui.tab_index(0)
      |> glui.style([
        s.h_px(420),
        s.w_percent(100),
        s.p(2),
        t.focus_visible(),
        s.at_max_width(760, [s.h(72)]),
      ]),
  ])
  |> glui.style(pane_style())
}

fn footer(model: Model) -> glui.Node(Msg) {
  let state = case model.phase, dirty(model) {
    Booting, _ | Opening(_, _), _ -> "正在打开…"
    Checking(_), _ -> "正在检查路径…"
    Writing, _ -> "正在保存…"
    _, True -> "尚未保存文件"
    _, False -> "无未保存的更改"
  }
  layout.column([
    layout.row([
      badge.badge_with(
        case dirty(model) {
          True -> badge.Warning
          False -> badge.Secondary
        },
        state,
        badge.styles(),
      )
        |> glui.role("status"),
      muted(int.to_string(string.code_unit_size(model.source)) <> " 字节"),
      muted("Ctrl/⌘ + N 新建 · O 打开 · S 保存 · Shift+P 预览"),
    ])
      |> glui.style([s.items_center(), s.gap(3), s.wrap()]),
    ..feedback(model)
  ])
  |> glui.prevent_close(dirty(model) && model.checkpoint != Stored)
  |> glui.style([s.gap(2)])
}

fn feedback(model: Model) -> List(glui.Node(Msg)) {
  let messages = case model.notice {
    "" -> []
    message -> [muted(message) |> glui.role("status")]
  }
  let read = case model.too_large {
    True -> [
      notice(alert.Warning, "超出文档大小限制", "最多可编辑 128 KiB，超出的输入未应用。"),
    ]
    False -> []
  }
  let write = case model.checkpoint {
    Failed -> [
      notice(alert.Destructive, "草稿备份失败", "关闭前请重试草稿备份，或将正文保存到文件。"),
      action_button("retry-draft", "重试草稿备份", button.Secondary, False, Flush),
    ]
    _ -> []
  }
  list.flatten([messages, read, write])
}

fn pane_style() -> List(s.Style) {
  [
    s.min_w(0),
    s.at_min_width(761, [s.basis_px(0), s.grow()]),
    s.at_max_width(760, [s.w_percent(100)]),
  ]
}

fn muted(value: String) -> glui.Node(msg) {
  typography.muted(value) |> glui.style([s.text_wrap()])
}
