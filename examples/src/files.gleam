import gleam/dict.{type Dict}
import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/set.{type Set}
import gleam/string
import glui
import glui/data
import glui/effect.{type Effect, type FileEntry}
import glui/native
import glui/style as s
import glui/subscription
import glui_shadcn/badge
import glui_shadcn/button
import glui_shadcn/card
import glui_shadcn/input
import glui_shadcn/layout
import glui_shadcn/textarea
import glui_shadcn/tokens as t
import glui_shadcn/typography

import lui_theme

/// Native window title and initial size in logical pixels.
pub const window = #("文件管理器", 1080, 720)

/// File operations are confined to this app's own data directory.
pub const permissions = ["filesystem"]

const row_height = 40

const editor_limit = 131_072

type Mode {
  DirectoryList
  FolderTree
}

type Entry {
  Entry(path: String, name: String, folder: Bool)
}

type Branch {
  Branch(entry: Entry, depth: Int)
}

type Document {
  Document(path: String, saved: String, draft: String)
}

type Prompt {
  NoPrompt
  Creating(folder: Bool, name: String)
  Deleting(entry: Entry)
}

type Status {
  Ready(String)
  Busy(String)
  Failed(String)
}

/// One sandbox browser, with a single open text document and its unsaved draft.
pub opaque type Model {
  Model(
    directory: String,
    entries: Dict(Int, Entry),
    children: Dict(String, List(Entry)),
    expanded: Set(String),
    branches: Dict(Int, Branch),
    mode: Mode,
    offset: Int,
    height: Int,
    document: Option(Document),
    prompt: Prompt,
    status: Status,
  )
}

/// User actions and completions of asynchronous sandbox operations.
pub opaque type Msg {
  Resize(Int, Int)
  Switch(Mode)
  Scroll(Int)
  Go(String)
  GoUp
  Refresh
  Collapse(String)
  Listed(String, String, Result(List(FileEntry), effect.Error))
  Open(Entry)
  Read(String, Result(String, effect.Error))
  Edit(String)
  Save
  Saved(Result(Nil, effect.Error))
  Discard
  StartCreate(Bool)
  Name(String)
  StartDelete(Entry)
  Confirm
  Cancel
  Created(Entry, Result(Nil, effect.Error))
  Deleted(Entry, Result(Nil, effect.Error))
}

/// Load the root listing. No data is created until a user confirms creation.
pub fn init() -> #(Model, Effect(Msg)) {
  let model =
    Model(
      directory: "",
      entries: dict.new(),
      children: dict.new(),
      expanded: set.from_list([""]),
      branches: index([Branch(Entry("", "沙箱根目录", True), 0)]),
      mode: DirectoryList,
      offset: 0,
      height: window.2,
      document: None,
      prompt: NoPrompt,
      status: Ready(""),
    )
  load(model, "", "")
}

/// Handle resize and save shortcuts. A window close saves an outstanding draft.
pub fn subscriptions(_model: Model) -> subscription.Subscription(Msg) {
  subscription.batch([
    subscription.resize(Resize),
    subscription.key("Ctrl+s", Save),
    subscription.close(Save),
  ])
}

fn index(items: List(a)) -> Dict(Int, a) {
  dict.from_list(
    list.index_map(items, fn(item, position) { #(position, item) }),
  )
}

fn child_of(directory: String, name: String) -> String {
  case directory {
    "" -> name
    _ -> directory <> "/" <> name
  }
}

fn parent_of(directory: String) -> String {
  directory
  |> string.split("/")
  |> list.reverse
  |> list.drop(1)
  |> list.reverse
  |> string.join("/")
}

fn path_label(path: String) -> String {
  "/" <> path
}

fn branches(model: Model) -> Dict(Int, Branch) {
  index(walk(model, [#([Entry("", "沙箱根目录", True)], 0)], []))
}

fn walk(
  model: Model,
  groups: List(#(List(Entry), Int)),
  acc: List(Branch),
) -> List(Branch) {
  case groups {
    [] -> list.reverse(acc)
    [#([], _), ..rest] -> walk(model, rest, acc)
    [#([entry, ..siblings], depth), ..rest] -> {
      let pending = [#(siblings, depth), ..rest]
      let pending = case
        set.contains(model.expanded, entry.path),
        dict.get(model.children, entry.path)
      {
        True, Ok(children) -> [#(children, depth + 1), ..pending]
        _, _ -> pending
      }
      walk(model, pending, [Branch(entry, depth), ..acc])
    }
  }
}

fn dirty(model: Model) -> Bool {
  case model.document {
    Some(doc) -> doc.saved != doc.draft
    None -> False
  }
}

fn busy(model: Model) -> Bool {
  case model.status {
    Busy(_) -> True
    _ -> False
  }
}

fn blocked(model: Model) -> Bool {
  busy(model) || model.prompt != NoPrompt
}

fn idle(model: Model) -> #(Model, Effect(Msg)) {
  #(model, effect.none())
}

fn failure(
  model: Model,
  operation: String,
  error: effect.Error,
) -> #(Model, Effect(Msg)) {
  let detail = case error {
    effect.InvalidPath -> "路径不在沙箱内，或名称无效。"
    effect.PermissionDenied -> "没有权限，请检查此应用的文件访问权限。"
    effect.NotFound -> "项目不存在，请刷新目录。"
    effect.AlreadyExists -> "同名项目已存在，原有内容没有更改。"
    effect.Timeout -> "请求超时"
    effect.Network(message)
    | effect.Io(message)
    | effect.Clipboard(message)
    | effect.InvalidRequest(message)
    | effect.Database(message)
    | effect.Platform(message) -> message
  }
  idle(Model(..model, status: Failed(operation <> "：" <> detail)))
}

fn load(
  model: Model,
  directory: String,
  after: String,
) -> #(Model, Effect(Msg)) {
  #(
    Model(..model, status: Busy("正在读取目录…")),
    native.list_files(directory, fn(result) { Listed(directory, after, result) }),
  )
}

fn viewport(model: Model) -> data.Viewport {
  let total = case model.mode {
    DirectoryList -> dict.size(model.entries)
    FolderTree -> dict.size(model.branches)
  }
  data.viewport(total, model.offset, list_height(model), row_height)
}

fn list_height(model: Model) -> Int {
  int.max(120, model.height - 374)
}

fn scroll(model: Model, delta: Int) -> Int {
  data.offset(data.scroll(viewport(model), delta))
}

fn affects(doc: Document, entry: Entry) -> Bool {
  doc.path == entry.path
  || { entry.folder && string.starts_with(doc.path, entry.path <> "/") }
}

/// Apply an interaction or storage completion; one filesystem job runs at a time.
pub fn update(model: Model, msg: Msg) -> #(Model, Effect(Msg)) {
  case msg {
    Resize(_, height) -> {
      let next = Model(..model, height: height)
      idle(Model(..next, offset: scroll(next, 0)))
    }
    Switch(mode) ->
      case blocked(model) || mode == model.mode {
        True -> idle(model)
        False -> idle(Model(..model, mode: mode, offset: 0))
      }
    Scroll(delta) ->
      case blocked(model) {
        True -> idle(model)
        False -> idle(Model(..model, offset: scroll(model, delta)))
      }
    Go(path) -> navigate(model, path)
    GoUp -> navigate(model, parent_of(model.directory))
    Refresh -> navigate(model, model.directory)
    Collapse(path) ->
      case blocked(model) {
        True -> idle(model)
        False -> {
          let next = Model(..model, expanded: set.delete(model.expanded, path))
          let next = Model(..next, branches: branches(next))
          idle(Model(..next, offset: scroll(next, 0)))
        }
      }
    Listed(_, _, Error(error)) -> failure(model, "无法读取目录", error)
    Listed(directory, after, Ok(items)) -> {
      let entries =
        list.map(items, fn(item) {
          Entry(child_of(directory, item.name), item.name, item.is_directory)
        })
      let folders = list.filter(entries, fn(entry) { entry.folder })
      let next =
        Model(
          ..model,
          directory: directory,
          entries: index(entries),
          children: dict.insert(model.children, directory, folders),
          expanded: set.insert(model.expanded, directory),
          offset: case directory == model.directory {
            True -> model.offset
            False if model.mode == FolderTree -> model.offset
            False -> 0
          },
          status: Ready(after),
        )
      let next = Model(..next, branches: branches(next))
      idle(Model(..next, offset: scroll(next, 0)))
    }
    Open(entry) -> open(model, entry)
    Read(_, Error(error)) -> failure(model, "无法打开文本文件", error)
    Read(path, Ok(text)) ->
      case string.code_unit_size(text) <= editor_limit {
        True -> #(
          Model(
            ..model,
            document: Some(Document(path, text, text)),
            status: Ready(""),
          ),
          effect.focus("file-editor"),
        )
        False -> idle(Model(..model, status: Failed("文件超过 128 KiB，无法在此编辑。")))
      }
    Edit(text) -> edit(model, text)
    Save -> save(model)
    Saved(Error(error)) -> failure(model, "保存失败，编辑内容仍保留", error)
    Saved(Ok(_)) -> {
      let document =
        option.map(model.document, fn(doc) { Document(..doc, saved: doc.draft) })
      idle(Model(..model, document: document, status: Ready("文件已保存")))
    }
    Discard ->
      case blocked(model) {
        True -> idle(model)
        False -> {
          let document =
            option.map(model.document, fn(doc) {
              Document(..doc, draft: doc.saved)
            })
          idle(Model(..model, document: document, status: Ready("已放弃未保存的更改")))
        }
      }
    StartCreate(folder) ->
      case blocked(model) {
        True -> idle(model)
        False -> #(
          Model(..model, prompt: Creating(folder, ""), status: Ready("")),
          effect.focus("file-name"),
        )
      }
    Name(name) ->
      case model.prompt {
        Creating(folder, _) ->
          idle(Model(..model, prompt: Creating(folder, name)))
        _ -> idle(model)
      }
    StartDelete(entry) ->
      case blocked(model), model.document {
        True, _ -> idle(model)
        False, Some(doc) if doc.draft != doc.saved ->
          case affects(doc, entry) {
            True -> idle(Model(..model, status: Failed("请先保存或放弃打开文件的更改。")))
            False -> start_delete(model, entry)
          }
        False, _ -> start_delete(model, entry)
      }
    Cancel ->
      case busy(model), model.prompt {
        True, _ | _, NoPrompt -> idle(model)
        False, Creating(folder, _) -> #(
          Model(..model, prompt: NoPrompt, status: Ready("")),
          effect.focus(case folder {
            True -> "new-folder"
            False -> "new-file"
          }),
        )
        False, Deleting(entry) -> #(
          Model(..model, prompt: NoPrompt, status: Ready("")),
          effect.focus("file-delete:" <> entry.path),
        )
      }
    Confirm -> confirm(model)
    Created(_, Error(error)) -> failure(model, "无法创建，请检查名称或重名项目", error)
    Created(entry, Ok(_)) -> {
      let document = case entry.folder || dirty(model) {
        True -> model.document
        False -> Some(Document(entry.path, "", ""))
      }
      let note = case entry.folder {
        True -> "文件夹已创建"
        False -> "文件已创建"
      }
      load(
        Model(..model, document: document, prompt: NoPrompt),
        model.directory,
        note,
      )
    }
    Deleted(_, Error(error)) -> failure(model, "无法删除，文件夹必须为空", error)
    Deleted(entry, Ok(_)) -> {
      let document = case model.document {
        Some(doc) ->
          case affects(doc, entry) {
            True -> None
            False -> model.document
          }
        None -> None
      }
      let next =
        Model(
          ..model,
          document: document,
          children: dict.delete(model.children, entry.path),
          expanded: set.delete(model.expanded, entry.path),
          prompt: NoPrompt,
        )
      load(next, model.directory, "项目已删除")
    }
  }
}

fn start_delete(model: Model, entry: Entry) -> #(Model, Effect(Msg)) {
  #(
    Model(..model, prompt: Deleting(entry), status: Ready("")),
    effect.focus("file-cancel"),
  )
}

fn navigate(model: Model, directory: String) -> #(Model, Effect(Msg)) {
  case blocked(model) {
    True -> idle(model)
    False -> load(model, directory, "")
  }
}

fn open(model: Model, entry: Entry) -> #(Model, Effect(Msg)) {
  case blocked(model), entry.folder, model.document {
    True, _, _ -> idle(model)
    False, True, _ -> navigate(model, entry.path)
    False, False, Some(doc) if doc.path == entry.path -> #(
      model,
      effect.focus("file-editor"),
    )
    False, False, Some(doc) if doc.draft != doc.saved ->
      idle(Model(..model, status: Failed("请先保存或放弃打开文件的更改。")))
    False, False, _ -> #(
      Model(..model, status: Busy("正在打开文件…")),
      effect.read_file(entry.path, fn(result) { Read(entry.path, result) }),
    )
  }
}

fn edit(model: Model, text: String) -> #(Model, Effect(Msg)) {
  case blocked(model), model.document {
    False, Some(doc) ->
      case string.code_unit_size(text) <= editor_limit {
        True ->
          idle(
            Model(
              ..model,
              document: Some(Document(..doc, draft: text)),
              status: Ready(""),
            ),
          )
        False -> idle(Model(..model, status: Failed("文本最多 128 KiB。")))
      }
    _, _ -> idle(model)
  }
}

fn save(model: Model) -> #(Model, Effect(Msg)) {
  case busy(model), model.document {
    False, Some(doc) if doc.draft != doc.saved -> #(
      Model(..model, status: Busy("正在保存…")),
      effect.write_file(doc.path, doc.draft, Saved),
    )
    _, _ -> idle(model)
  }
}

fn confirm(model: Model) -> #(Model, Effect(Msg)) {
  case busy(model), model.prompt {
    True, _ | _, NoPrompt -> idle(model)
    False, Creating(folder, input) -> {
      let name = string.trim(input)
      case valid_name(name) {
        False ->
          idle(Model(..model, status: Failed("请输入名称，不能含路径分隔符，也不能是 . 或 ..。")))
        True -> {
          let entry = Entry(child_of(model.directory, name), name, folder)
          let finished = fn(result) { Created(entry, result) }
          #(Model(..model, status: Busy("正在创建…")), case folder {
            True -> native.make_directory(entry.path, finished)
            False -> native.create_file(entry.path, "", finished)
          })
        }
      }
    }
    False, Deleting(entry) -> {
      let finished = fn(result) { Deleted(entry, result) }
      #(Model(..model, status: Busy("正在删除…")), case entry.folder {
        True -> native.remove_directory(entry.path, finished)
        False -> effect.remove_file(entry.path, finished)
      })
    }
  }
}

fn valid_name(name: String) -> Bool {
  name != ""
  && name != "."
  && name != ".."
  && !string.contains(name, "/")
  && !string.contains(name, "\\")
}

/// Render the directory browser, editing pane, and inline creation/deletion prompts.
pub fn view(model: Model) -> glui.Node(Msg) {
  layout.column([
    layout.column([
      typography.heading(1, "文件管理器") |> glui.style([s.text_px(24)]),
      muted("此应用的沙箱 · 可创建文件夹和编辑 UTF-8 文本"),
    ])
      |> glui.style([s.gap(1)]),
    group("目录操作", [
      action_button(
        "files-up",
        "上一级",
        button.Secondary,
        blocked(model) || model.directory == "",
        GoUp,
      ),
      action_button(
        "files-refresh",
        "刷新",
        button.Ghost,
        blocked(model),
        Refresh,
      ),
      layout.spacer(),
      action_button(
        "new-folder",
        "新建文件夹",
        button.Secondary,
        blocked(model),
        StartCreate(True),
      ),
      action_button(
        "new-file",
        "新建文件",
        button.Default,
        blocked(model),
        StartCreate(False),
      ),
    ]),
    status_view(model),
    row([browser(model), editor(model)])
      |> glui.style([s.stretch(), s.gap(4), s.grow(), s.min_h(0)]),
  ])
  |> glui.role("main")
  |> glui.prevent_close(dirty(model) || busy(model))
  |> glui.style([
    s.bg_token("surface"),
    s.text_token("text"),
    s.w_percent(100),
    s.h_percent(100),
    s.p(6),
    s.gap(4),
    s.scroll(),
    s.at_max_width(760, [s.p(3), s.gap(2)]),
  ])
  |> lui_theme.dark()
}

fn browser(model: Model) -> glui.Node(Msg) {
  let delta = list_height(model) - row_height
  card.card([
    layout.column([
      typography.heading(3, "目录") |> glui.style([s.text_px(15)]),
      typography.text(path_label(model.directory)) |> glui.style([s.truncate()]),
    ])
      |> glui.style([s.gap(1)]),
    group("浏览方式", [
      mode_button(model, DirectoryList, "mode-list", "列表"),
      mode_button(model, FolderTree, "mode-tree", "目录树"),
    ]),
    directory_view(model),
    group("浏览更多项目", [
      action_button(
        "files-prev",
        "向上翻",
        button.Ghost,
        blocked(model) || scroll(model, -delta) == model.offset,
        Scroll(-delta),
      ),
      action_button(
        "files-next",
        "向下翻",
        button.Ghost,
        blocked(model) || scroll(model, delta) == model.offset,
        Scroll(delta),
      ),
    ]),
  ])
  |> glui.role("navigation")
  |> glui.label("沙箱目录浏览")
  |> glui.style([s.w(75), s.p(3), s.gap(2), s.at_max_width(760, [s.w(55)])])
}

fn mode_button(
  model: Model,
  mode: Mode,
  id: String,
  label: String,
) -> glui.Node(Msg) {
  action_button(id, label, button.Ghost, blocked(model), Switch(mode))
  |> glui.selected(model.mode == mode)
  |> glui.style([s.selected([s.bg_token("selection"), s.text_token("accent")])])
}

fn directory_view(model: Model) -> glui.Node(Msg) {
  case model.mode, dict.size(model.entries), busy(model) {
    DirectoryList, 0, False ->
      layout.column([muted("此文件夹为空")])
      |> glui.style([s.h_px(list_height(model)), s.py(2)])
    _, _, _ ->
      data.virtual_list(
        "file-viewport",
        viewport(model),
        fn(position) {
          case model.mode {
            DirectoryList ->
              case dict.get(model.entries, position) {
                Ok(entry) -> file_row(model, entry)
                Error(_) -> glui.row([])
              }
            FolderTree ->
              case dict.get(model.branches, position) {
                Ok(branch) -> tree_row(model, branch)
                Error(_) -> glui.row([])
              }
          }
        },
        Scroll,
      )
      |> glui.label("可滚动的目录项目")
      |> glui.tab_index(0)
      |> glui.listen("key_down", False, fn(key) {
        let page = list_height(model) - row_height
        let delta = case key {
          "PageUp" -> -page
          "PageDown" -> page
          "ArrowUp" -> -row_height
          "ArrowDown" -> row_height
          _ -> 0
        }
        #(Scroll(delta), !blocked(model) && delta != 0)
      })
  }
}

fn file_row(model: Model, entry: Entry) -> glui.Node(Msg) {
  let selected = case model.document {
    Some(doc) -> doc.path == entry.path
    None -> False
  }
  let kind = case entry.folder {
    True -> "文件夹"
    False -> "文件"
  }
  row([
    badge.badge_with(badge.Secondary, kind, badge.styles()),
    row_button(
      "file-open:" <> entry.path,
      entry.name,
      selected,
      blocked(model),
      Open(entry),
    ),
    action_button(
      "file-delete:" <> entry.path,
      "删除",
      button.Ghost,
      blocked(model),
      StartDelete(entry),
    )
      |> glui.label("删除 " <> entry.name),
  ])
  |> glui.style([s.gap(1), s.h_px(row_height), s.clip()])
}

fn tree_row(model: Model, branch: Branch) -> glui.Node(Msg) {
  let entry = branch.entry
  let open = set.contains(model.expanded, entry.path)
  row([
    row_button(
      "tree-open:" <> entry.path,
      entry.name,
      model.directory == entry.path,
      blocked(model),
      Go(entry.path),
    ),
    case entry.path {
      "" -> glui.row([])
      _ ->
        action_button(
          "tree-toggle:" <> entry.path,
          case open {
            True -> "收起"
            False -> "展开"
          },
          button.Ghost,
          blocked(model),
          case open {
            True -> Collapse(entry.path)
            False -> Go(entry.path)
          },
        )
        |> glui.label(
          case open {
            True -> "收起 "
            False -> "展开 "
          }
          <> entry.name,
        )
    },
  ])
  |> glui.style([
    s.h_px(row_height),
    s.gap(1),
    s.padding(0, 0, 0, 12 * int.min(branch.depth, 5)),
    s.clip(),
  ])
}

fn row_button(
  id: String,
  title: String,
  selected: Bool,
  disabled: Bool,
  msg: Msg,
) -> glui.Node(Msg) {
  action_button(id, title, button.Ghost, disabled, msg)
  |> glui.selected(selected)
  |> glui.style([
    s.start(),
    s.px(2),
    s.basis_px(0),
    s.grow(),
    s.min_w(0),
    s.truncate(),
    s.selected([s.bg_token("selection"), s.text_token("accent")]),
  ])
}

fn editor(model: Model) -> glui.Node(Msg) {
  let body = case model.document {
    None ->
      layout.column([
        typography.heading(2, "文本编辑器") |> glui.style([s.text_px(18)]),
        muted("从列表选择文件，或新建一个空白文本文件。"),
      ])
      |> glui.style([s.gap(2)])
    Some(doc) ->
      layout.column([
        typography.heading(2, path_label(doc.path))
          |> glui.style([s.text_px(18)])
          |> glui.style([s.truncate()]),
        textarea.textarea_with(
          textarea.Config(
            ..textarea.config("file-editor", "文本内容", doc.draft, Edit),
            placeholder: "输入文本…",
            disabled: blocked(model),
            on_submit: Some(Save),
          ),
          textarea.styles(),
        )
          |> glui.style([s.grow(), s.shrink(), s.min_h(24)]),
        group("文件编辑", [
          action_button(
            "file-save",
            "保存",
            button.Default,
            !dirty(model) || blocked(model),
            Save,
          ),
          action_button(
            "file-discard",
            "放弃更改",
            button.Ghost,
            !dirty(model) || blocked(model),
            Discard,
          ),
          muted(case dirty(model) {
            True -> "尚未保存"
            False -> "无未保存的更改"
          }),
        ]),
      ])
      |> glui.style([s.grow(), s.min_h(24)])
  }
  let content = case model.prompt {
    NoPrompt -> [body]
    _ -> [prompt(model), body]
  }
  card.card(content)
  |> glui.style([s.min_w(0), s.basis_px(0), s.grow(), s.p(4)])
}

fn prompt(model: Model) -> glui.Node(Msg) {
  case model.prompt {
    Creating(folder, name) ->
      card.header([
        typography.heading(3, case folder {
          True -> "新建文件夹"
          False -> "新建文件"
        })
          |> glui.style([s.text_px(15)]),
        input.input_with(
          input.Config(
            ..input.config("file-name", "名称", name, Name),
            placeholder: "输入名称",
            disabled: busy(model),
            on_submit: Some(Confirm),
          ),
          input.styles(),
        ),
        prompt_actions(model, "创建"),
      ])
    Deleting(entry) ->
      card.header([
        typography.heading(3, "确认删除") |> glui.style([s.text_px(15)]),
        typography.text(path_label(entry.path)) |> glui.style([s.text_wrap()]),
        muted(case entry.folder {
          True -> "只能删除空文件夹，此操作无法撤销。"
          False -> "文件将被永久删除，此操作无法撤销。"
        }),
        prompt_actions(model, "确认删除"),
      ])
    NoPrompt -> glui.column([])
  }
}

fn prompt_actions(model: Model, title: String) -> glui.Node(Msg) {
  group("确认操作", [
    action_button("file-cancel", "取消", button.Secondary, busy(model), Cancel),
    action_button("file-confirm", title, button.Default, busy(model), Confirm),
  ])
}

fn status_view(model: Model) -> glui.Node(Msg) {
  case model.status {
    Ready("") ->
      muted(int.to_string(dict.size(model.entries)) <> " 个项目")
      |> glui.role("status")
    Ready(text) | Busy(text) -> muted(text) |> glui.role("status")
    Failed(text) ->
      row([
        typography.small("操作失败") |> glui.style([s.text_token("danger")]),
        typography.text(text)
          |> glui.style([s.min_w(0), s.grow(), s.text_wrap()]),
      ])
      |> glui.role("alert")
      |> glui.style([s.items_start()])
  }
}

fn muted(text: String) -> glui.Node(msg) {
  typography.muted(text) |> glui.style([s.text_px(13)])
}

fn row(children) {
  layout.row(children)
  |> glui.style([t.gap(t.Space3), s.items_center(), s.start()])
}

fn group(label, children) {
  row(children)
  |> glui.role("group")
  |> glui.label(label)
  |> glui.style([t.gap(t.Space2), s.wrap()])
}

fn action_button(id, text, variant, disabled, msg) {
  button.button_with(
    button.Config(id, variant, button.DefaultSize(t.Md), disabled, msg, [
      glui.text(text),
    ]),
    button.styles(),
  )
}
