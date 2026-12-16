import gleam/float
import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import glui
import glui/effect.{type Effect}
import glui/native
import glui/style as s
import glui/subscription
import glui/window as desktop
import glui_shadcn/button
import glui_shadcn/card
import glui_shadcn/label
import glui_shadcn/layout
import glui_shadcn/separator
import glui_shadcn/switch
import glui_shadcn/typography
import lui_theme

pub const window = #("桌面工作台", 860, 730)

pub const permissions = [
  "menu", "tray", "global-shortcut", "file_drop", "clipboard", "notifications",
  "file_picker", "open_links",
]

pub type Model {
  Model(
    id: String,
    display: Option(desktop.Display),
    files: List(String),
    clipboard: String,
    status: String,
    warning: Bool,
    lock_close: Bool,
    shortcut: Bool,
  )
}

pub type Msg {
  WindowId(String)
  Display(Result(desktop.Display, desktop.DecodeError))
  Displays(Result(List(desktop.Monitor), desktop.DecodeError))
  Dropped(Result(List(String), desktop.DecodeError))
  Open(String)
  Opened(String)
  Minimize
  Maximize
  Fullscreen
  Close
  CloseRequested
  LockClose(Bool)
  DisplaysRequest
  MenuInstall
  TrayInstall
  TrayRemove
  Action(String)
  ShortcutBind
  ShortcutRelease
  ShortcutRegistered(Result(desktop.Shortcut, desktop.DecodeError))
  ShortcutReleased(String)
  ShortcutUsed(String)
  Pick
  Picked(Result(String, effect.Error))
  Copy
  Copied(Result(Nil, effect.Error))
  Paste
  Pasted(Result(String, effect.Error))
  Notify
  Link
  NativeDone(String, Result(Nil, effect.Error))
  Report(String)
  Failed(String)
}

pub fn init() -> #(Model, Effect(Msg)) {
  #(
    Model("main", None, [], "", "拖入文件，或用系统文件选择器选择。", False, False, False),
    effect.none(),
  )
}

pub fn subscriptions(_model: Model) -> subscription.Subscription(Msg) {
  subscription.batch([
    desktop.on_id(WindowId),
    desktop.on_opened(Opened),
    desktop.on_display(Display),
    desktop.on_displays(Displays),
    desktop.on_file_drop(Dropped),
    desktop.on_menu(Action),
    desktop.on_tray(Action),
    desktop.on_shortcut(ShortcutUsed),
    desktop.on_shortcut_registered(ShortcutRegistered),
    desktop.on_error(Failed),
    subscription.platform("shortcut_unregistered", ShortcutReleased),
    subscription.platform("menu_set", fn(_) { Report("系统菜单已安装。") }),
    subscription.platform("tray_set", fn(_) { Report("托盘图标已显示。") }),
    subscription.platform("tray_cleared", fn(_) { Report("托盘图标已移除。") }),
    subscription.close(CloseRequested),
  ])
}

fn actions() -> List(desktop.MenuItem) {
  [
    desktop.MenuItem("preview", "打开透明预览", True),
    desktop.MenuItem("displays", "读取显示器", True),
    desktop.MenuItem("close", "关闭此窗口", True),
  ]
}

pub fn update(model: Model, msg: Msg) -> #(Model, Effect(Msg)) {
  case msg {
    WindowId(id) -> #(Model(..model, id: id), desktop.set_title(title(id)))
    Display(Ok(display)) -> #(
      Model(..model, display: Some(display)),
      effect.none(),
    )
    Display(Error(error))
    | Displays(Error(error))
    | Dropped(Error(error))
    | ShortcutRegistered(Error(error)) ->
      case error {
        desktop.MalformedJson(reason) -> failed(model, reason)
        desktop.InvalidResponse -> failed(model, "原生桌面响应无效")
      }
    Failed(error) -> failed(model, error)
    Displays(Ok(monitors)) ->
      report(model, "已读取 " <> int.to_string(list.length(monitors)) <> " 台显示器。")
    Dropped(Ok(paths)) -> selected(model, paths)
    Open(id) -> #(
      Model(..model, status: "正在打开子窗口…", warning: False),
      desktop.open(id),
    )
    Opened(id) -> report(model, "已打开：" <> title(id))
    Minimize -> #(model, desktop.minimize())
    Maximize -> #(model, desktop.toggle_maximize())
    Fullscreen -> #(model, desktop.fullscreen(!is_fullscreen(model.display)))
    Close -> #(model, desktop.close())
    CloseRequested ->
      case model.lock_close {
        True -> report(model, "此窗口受保护。关闭保护后可重试。")
        False -> #(model, effect.none())
      }
    LockClose(locked) ->
      report(Model(..model, lock_close: locked), case locked {
        True -> "已保护此窗口。"
        False -> "此窗口可关闭。"
      })
    DisplaysRequest -> #(model, desktop.query_displays())
    MenuInstall -> #(model, desktop.set_menu([desktop.Menu("窗口", actions())]))
    TrayInstall -> #(model, desktop.set_tray("桌面工作台", actions()))
    TrayRemove -> #(model, desktop.clear_tray())
    Action("preview") -> #(
      Model(..model, status: "系统菜单：打开透明预览。", warning: False),
      desktop.open("preview"),
    )
    Action("displays") -> #(model, desktop.query_displays())
    Action("close") -> #(model, desktop.close())
    Action(_) -> #(model, effect.none())
    ShortcutBind -> #(
      Model(..model, status: "正在请求系统快捷键…", warning: False),
      desktop.register_shortcut("preview", "打开桌面预览", "Ctrl+Alt+D"),
    )
    ShortcutRelease -> #(model, desktop.unregister_shortcut("preview"))
    ShortcutRegistered(Ok(desktop.Shortcut(_, trigger))) ->
      report(Model(..model, shortcut: True), "系统快捷键已绑定：" <> trigger)
    ShortcutReleased(_) -> report(Model(..model, shortcut: False), "系统快捷键已释放。")
    ShortcutUsed(_) -> #(
      Model(..model, status: "系统快捷键已触发。", warning: False),
      desktop.open("preview"),
    )
    Pick -> #(model, native.pick_file(Picked))
    Picked(Ok(path)) -> selected(model, [path])
    Picked(Error(effect.NotFound)) -> report(model, "未选择文件。")
    Picked(Error(error))
    | Copied(Error(error))
    | Pasted(Error(error))
    | NativeDone(_, Error(error)) -> failed(model, effect_message(error))
    Copy ->
      case model.files {
        [first, ..] -> #(model, effect.write_clipboard(first, Copied))
        [] -> #(model, effect.write_clipboard("桌面工作台", Copied))
      }
    Copied(Ok(_)) -> report(model, "已复制到系统剪贴板。")
    Paste -> #(model, effect.read_clipboard(Pasted))
    Pasted(Ok(text)) -> report(Model(..model, clipboard: text), "已读取系统剪贴板。")
    Notify -> #(
      model,
      native.notify("桌面工作台", "系统通知已送达。", fn(result) {
        NativeDone("系统已接收通知。", result)
      }),
    )
    Link -> #(
      model,
      native.open_link("https://gleam.run/", fn(result) {
        NativeDone("链接已交给默认浏览器。", result)
      }),
    )
    NativeDone(message, Ok(_)) | Report(message) -> report(model, message)
  }
}

fn is_fullscreen(display: Option(desktop.Display)) -> Bool {
  case display {
    Some(display) -> display.mode == "fullscreen"
    None -> False
  }
}

fn title(id: String) -> String {
  case id {
    "main" -> "桌面工作台"
    "preview" -> "透明预览"
    _ -> "系统边框窗口"
  }
}

fn report(model: Model, status: String) -> #(Model, Effect(Msg)) {
  #(Model(..model, status: status, warning: False), effect.none())
}

fn effect_message(error: effect.Error) -> String {
  case error {
    effect.NotFound -> "未找到"
    effect.InvalidPath -> "路径无效"
    effect.PermissionDenied -> "权限不足"
    effect.Timeout -> "请求超时"
    effect.AlreadyExists -> "已存在"
    effect.Network(message)
    | effect.Io(message)
    | effect.Clipboard(message)
    | effect.InvalidRequest(message)
    | effect.Database(message)
    | effect.Platform(message) -> message
  }
}

fn failed(model: Model, status: String) -> #(Model, Effect(Msg)) {
  #(Model(..model, status: "未完成：" <> status, warning: True), effect.none())
}

fn selected(model: Model, paths: List(String)) -> #(Model, Effect(Msg)) {
  report(
    Model(..model, files: paths),
    "已接收 " <> int.to_string(list.length(paths)) <> " 个文件。",
  )
}

fn support(display: Option(desktop.Display)) -> String {
  case display {
    None -> "等待系统提供显示器信息。"
    Some(display) -> {
      let name = case display.monitor {
        Some(desktop.Monitor(name: Some(name), ..)) -> name
        _ -> "当前显示器"
      }
      let position = case display.position_supported, display.x, display.y {
        True, Some(x), Some(y) ->
          "位置 " <> int.to_string(x) <> ", " <> int.to_string(y)
        True, _, _ -> "位置由系统安排"
        False, _, _ -> "位置由 Wayland 合成器管理"
      }
      name
      <> " · "
      <> int.to_string(display.physical_width)
      <> " × "
      <> int.to_string(display.physical_height)
      <> " px · "
      <> float.to_string(display.scale)
      <> "× · "
      <> position
    }
  }
}

fn status(model: Model) -> glui.Node(Msg) {
  typography.text(model.status)
  |> glui.role("status")
  |> glui.style([
    s.text_wrap(),
    case model.warning {
      True -> s.text_token("danger")
      False -> s.text_token("accent")
    },
  ])
}

fn quiet(id: String, label: String, message: Msg) -> glui.Node(Msg) {
  button.ghost(label, message)
  |> glui.id(id)
  |> glui.role("button")
  |> glui.label(label)
  |> glui.tab_index(0)
}

fn titlebar(model: Model) -> glui.Node(Msg) {
  layout.row([
    layout.row([label.label(title(model.id)), layout.spacer()])
      |> glui.style([s.gap(3), s.items_center(), s.start()])
      |> desktop.drag_region()
      |> glui.style([s.grow(), s.h_px(48), s.px(3)]),
    quiet("minimize", "最小化", Minimize),
    quiet("maximize", "最大化 / 还原", Maximize),
    quiet("close", "关闭", Close),
  ])
  |> glui.style([s.gap(3), s.items_center(), s.start()])
  |> glui.style([s.gap(1), s.px(3), s.bg_token("subtle")])
}

fn selection(files: List(String)) -> glui.Node(Msg) {
  case files {
    [] -> typography.text("未选择文件") |> glui.style([s.text_token("muted")])
    [first, ..] -> typography.text(first) |> glui.style([s.text_wrap()])
  }
}

fn main_content(model: Model) -> glui.Node(Msg) {
  layout.column([
    layout.column([
      typography.heading(1, "桌面工作台"),
      typography.text(support(model.display))
        |> glui.style([s.text_token("muted"), s.text_wrap()]),
      button.button_group([
        button.button("打开透明预览", Open("preview"))
          |> glui.id("open-preview")
          |> glui.role("button")
          |> glui.label("打开透明预览")
          |> glui.tab_index(0),
        button.secondary("打开系统边框窗口", Open("reference"))
          |> glui.id("open-reference")
          |> glui.role("button")
          |> glui.label("打开系统边框窗口")
          |> glui.tab_index(0),
        quiet("displays", "读取显示器", DisplaysRequest),
        quiet(
          "fullscreen",
          case is_fullscreen(model.display) {
            True -> "退出全屏"
            False -> "全屏"
          },
          Fullscreen,
        ),
      ])
        |> glui.label("窗口操作")
        |> glui.style([s.wrap(), s.gap(2)]),
    ])
      |> glui.style([s.gap(3), s.stretch(), s.start()]),
    card.card([
      typography.heading(2, "文件与剪贴板"),
      selection(model.files),
      button.button_group([
        button.secondary("选择文件", Pick)
          |> glui.id("pick")
          |> glui.role("button")
          |> glui.label("选择文件")
          |> glui.tab_index(0),
        quiet(
          "copy",
          case model.files {
            [] -> "复制工作台名称"
            _ -> "复制路径"
          },
          Copy,
        ),
        quiet("paste", "读取剪贴板", Paste),
      ])
        |> glui.label("文件操作")
        |> glui.style([s.wrap(), s.gap(2)]),
      case model.clipboard {
        "" -> glui.row([])
        text -> typography.text(text) |> glui.style([s.text_wrap()])
      },
      status(model),
    ])
      |> glui.style([s.p(5), s.gap(3)]),
    layout.column([
      typography.heading(2, "系统集成"),
      button.button_group([
        quiet("menu", "安装菜单", MenuInstall),
        quiet("tray", "显示托盘", TrayInstall),
        quiet("tray-remove", "移除托盘", TrayRemove),
        button.ghost(
          case model.shortcut {
            True -> "释放快捷键"
            False -> "绑定快捷键"
          },
          case model.shortcut {
            True -> ShortcutRelease
            False -> ShortcutBind
          },
        )
          |> glui.id("shortcut")
          |> glui.role("button")
          |> glui.label(case model.shortcut {
            True -> "释放快捷键"
            False -> "绑定快捷键"
          })
          |> glui.tab_index(0),
        quiet("notify", "发送通知", Notify),
        quiet("link", "打开 Gleam 网站", Link),
      ])
        |> glui.label("系统菜单与通知")
        |> glui.style([s.wrap(), s.gap(2)]),
      switch.switch("lock", "保护此窗口不关闭", model.lock_close, False, LockClose),
    ])
      |> glui.style([s.gap(3), s.stretch(), s.start()]),
  ])
  |> glui.style([s.gap(3), s.stretch(), s.start()])
  |> glui.style([
    s.grow(),
    s.shrink(),
    s.scroll(),
    s.p(6),
    s.gap(5),
    s.bg_token("surface"),
  ])
}

fn child_content(model: Model) -> glui.Node(Msg) {
  layout.column([
    typography.heading(1, title(model.id)),
    typography.text(case model.id {
      "preview" -> "此窗口的圆角外侧应显示桌面或后方窗口。"
      _ -> "此窗口使用系统标题栏，与主窗口各自保存大小与位置。"
    })
      |> glui.style([s.text_wrap()]),
    typography.text(support(model.display))
      |> glui.style([s.text_token("muted"), s.text_wrap()]),
    separator.separator(),
    switch.switch("lock", "保护此窗口不关闭", model.lock_close, False, LockClose),
    quiet("child-close", "关闭此窗口", Close),
    case model.files {
      [] -> glui.row([])
      _ -> selection(model.files)
    },
    status(model),
  ])
  |> glui.style([s.gap(3), s.stretch(), s.start()])
  |> glui.style([s.grow(), s.p(6), s.gap(4), s.bg_token("surface")])
}

pub fn view(model: Model) -> glui.Node(Msg) {
  let transparent = model.id == "preview"
  let decorated = model.id != "main" && !transparent
  let content = case model.id {
    "main" -> main_content(model)
    _ -> child_content(model)
  }
  let chrome = case decorated {
    True -> glui.row([])
    False -> titlebar(model)
  }
  glui.column([
    glui.column([chrome, content])
    |> glui.style([
      s.grow(),
      s.stretch(),
      s.bg_token("surface"),
      case transparent {
        True -> s.rounded_px(16)
        False -> s.rounded_px(0)
      },
      s.corners_continuous(),
    ]),
  ])
  |> glui.prevent_close(model.lock_close)
  |> desktop.configure(
    decorated: decorated,
    transparent: transparent,
    persist_placement: True,
  )
  |> glui.style([
    s.stretch(),
    s.text_token("text"),
    case transparent {
      True -> s.p(4)
      False -> s.p(0)
    },
  ])
  |> lui_theme.dark()
}
