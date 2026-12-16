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
import glui_shadcn/theme
import glui_shadcn/typography

pub const window = #("Desktop tools", 860, 730)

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
    Model(
      "main",
      None,
      [],
      "",
      "Drop files here or choose a file.",
      False,
      False,
      False,
    ),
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
    subscription.platform("menu_set", fn(_) { Report("Window menu added.") }),
    subscription.platform("tray_set", fn(_) { Report("Tray icon shown.") }),
    subscription.platform("tray_cleared", fn(_) { Report("Tray icon removed.") }),
    subscription.close(CloseRequested),
  ])
}

fn actions() -> List(desktop.MenuItem) {
  [
    desktop.MenuItem("preview", "Open transparent preview", True),
    desktop.MenuItem("displays", "List displays", True),
    desktop.MenuItem("close", "Close window", True),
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
        desktop.InvalidResponse ->
          failed(model, "Invalid response from the desktop")
      }
    Failed(error) -> failed(model, error)
    Displays(Ok(monitors)) ->
      report(model, "Displays found: " <> int.to_string(list.length(monitors)))
    Dropped(Ok(paths)) -> selected(model, paths)
    Open(id) -> #(
      Model(..model, status: "Opening window…", warning: False),
      desktop.open(id),
    )
    Opened(id) -> report(model, "Opened: " <> title(id))
    Minimize -> #(model, desktop.minimize())
    Maximize -> #(model, desktop.toggle_maximize())
    Fullscreen -> #(model, desktop.fullscreen(!is_fullscreen(model.display)))
    Close -> #(model, desktop.close())
    CloseRequested ->
      case model.lock_close {
        True -> report(model, "Turn off close protection to close this window.")
        False -> #(model, effect.none())
      }
    LockClose(locked) ->
      report(Model(..model, lock_close: locked), case locked {
        True -> "Close protection is on."
        False -> "Close protection is off."
      })
    DisplaysRequest -> #(model, desktop.query_displays())
    MenuInstall -> #(
      model,
      desktop.set_menu([desktop.Menu("Window", actions())]),
    )
    TrayInstall -> #(model, desktop.set_tray("Desktop tools", actions()))
    TrayRemove -> #(model, desktop.clear_tray())
    Action("preview") -> #(
      Model(..model, status: "Opening transparent preview…", warning: False),
      desktop.open("preview"),
    )
    Action("displays") -> #(model, desktop.query_displays())
    Action("close") -> #(model, desktop.close())
    Action(_) -> #(model, effect.none())
    ShortcutBind -> #(
      Model(..model, status: "Registering global shortcut…", warning: False),
      desktop.register_shortcut(
        "preview",
        "Open transparent preview",
        "Ctrl+Alt+D",
      ),
    )
    ShortcutRelease -> #(model, desktop.unregister_shortcut("preview"))
    ShortcutRegistered(Ok(desktop.Shortcut(_, trigger))) ->
      report(
        Model(..model, shortcut: True),
        "Global shortcut registered: " <> trigger,
      )
    ShortcutReleased(_) ->
      report(Model(..model, shortcut: False), "Global shortcut removed.")
    ShortcutUsed(_) -> #(
      Model(..model, status: "Global shortcut activated.", warning: False),
      desktop.open("preview"),
    )
    Pick -> #(model, native.pick_file(Picked))
    Picked(Ok(path)) -> selected(model, [path])
    Picked(Error(effect.NotFound)) -> report(model, "No file selected.")
    Picked(Error(error))
    | Copied(Error(error))
    | Pasted(Error(error))
    | NativeDone(_, Error(error)) -> failed(model, effect_message(error))
    Copy ->
      case model.files {
        [first, ..] -> #(model, effect.write_clipboard(first, Copied))
        [] -> #(model, effect.write_clipboard("Desktop tools", Copied))
      }
    Copied(Ok(_)) -> report(model, "Copied to clipboard.")
    Paste -> #(model, effect.read_clipboard(Pasted))
    Pasted(Ok(text)) ->
      report(Model(..model, clipboard: text), "Read clipboard contents.")
    Notify -> #(
      model,
      native.notify(
        "Desktop tools",
        "This is a test notification from Glui.",
        fn(result) { NativeDone("Notification sent.", result) },
      ),
    )
    Link -> #(
      model,
      native.open_link("https://gleam.run/", fn(result) {
        NativeDone("Sent the link to your default browser.", result)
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
    "main" -> "Desktop tools"
    "preview" -> "Transparent preview"
    _ -> "Native title bar"
  }
}

fn report(model: Model, status: String) -> #(Model, Effect(Msg)) {
  #(Model(..model, status: status, warning: False), effect.none())
}

fn effect_message(error: effect.Error) -> String {
  case error {
    effect.NotFound -> "Not found"
    effect.InvalidPath -> "Invalid path"
    effect.PermissionDenied -> "Permission denied"
    effect.Timeout -> "Request timed out"
    effect.AlreadyExists -> "Already exists"
    effect.Network(message)
    | effect.Io(message)
    | effect.Clipboard(message)
    | effect.InvalidRequest(message)
    | effect.Database(message)
    | effect.Platform(message) -> message
  }
}

fn failed(model: Model, status: String) -> #(Model, Effect(Msg)) {
  #(Model(..model, status: "Error: " <> status, warning: True), effect.none())
}

fn selected(model: Model, paths: List(String)) -> #(Model, Effect(Msg)) {
  report(
    Model(..model, files: paths),
    "Files received: " <> int.to_string(list.length(paths)),
  )
}

fn support(display: Option(desktop.Display)) -> String {
  case display {
    None -> "Waiting for display information…"
    Some(display) -> {
      let name = case display.monitor {
        Some(desktop.Monitor(name: Some(name), ..)) -> name
        _ -> "Current display"
      }
      let position = case display.position_supported, display.x, display.y {
        True, Some(x), Some(y) ->
          "Position: " <> int.to_string(x) <> ", " <> int.to_string(y)
        True, _, _ -> "System-managed position"
        False, _, _ -> "Wayland controls window placement"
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
    quiet("minimize", "Minimize", Minimize),
    quiet("maximize", "Maximize / restore", Maximize),
    quiet("close", "Close", Close),
  ])
  |> glui.style([s.gap(3), s.items_center(), s.start()])
  |> glui.style([s.gap(1), s.px(3), s.bg_token("subtle")])
}

fn selection(files: List(String)) -> glui.Node(Msg) {
  case files {
    [] ->
      typography.text("No file selected") |> glui.style([s.text_token("muted")])
    [first, ..] -> typography.text(first) |> glui.style([s.text_wrap()])
  }
}

fn main_content(model: Model) -> glui.Node(Msg) {
  layout.column([
    layout.column([
      typography.heading(1, "Desktop tools"),
      typography.text(support(model.display))
        |> glui.style([s.text_token("muted"), s.text_wrap()]),
      button.button_group([
        button.button("Open transparent preview", Open("preview"))
          |> glui.id("open-preview")
          |> glui.role("button")
          |> glui.label("Open transparent preview")
          |> glui.tab_index(0),
        button.secondary("Open window with native title bar", Open("reference"))
          |> glui.id("open-reference")
          |> glui.role("button")
          |> glui.label("Open window with native title bar")
          |> glui.tab_index(0),
        quiet("displays", "List displays", DisplaysRequest),
        quiet(
          "fullscreen",
          case is_fullscreen(model.display) {
            True -> "Exit full screen"
            False -> "Full screen"
          },
          Fullscreen,
        ),
      ])
        |> glui.label("Window controls")
        |> glui.style([s.wrap(), s.gap(2)]),
    ])
      |> glui.style([s.gap(3), s.stretch(), s.start()]),
    card.card([
      typography.heading(2, "Files and clipboard"),
      selection(model.files),
      button.button_group([
        button.secondary("Choose file", Pick)
          |> glui.id("pick")
          |> glui.role("button")
          |> glui.label("Choose file")
          |> glui.tab_index(0),
        quiet(
          "copy",
          case model.files {
            [] -> "Copy app name"
            _ -> "Copy file path"
          },
          Copy,
        ),
        quiet("paste", "Read clipboard", Paste),
      ])
        |> glui.label("File actions")
        |> glui.style([s.wrap(), s.gap(2)]),
      case model.clipboard {
        "" -> glui.row([])
        text -> typography.text(text) |> glui.style([s.text_wrap()])
      },
      status(model),
    ])
      |> glui.style([s.p(5), s.gap(3)]),
    layout.column([
      typography.heading(2, "System integrations"),
      button.button_group([
        quiet("menu", "Add menu", MenuInstall),
        quiet("tray", "Show tray icon", TrayInstall),
        quiet("tray-remove", "Remove tray icon", TrayRemove),
        button.ghost(
          case model.shortcut {
            True -> "Remove shortcut"
            False -> "Register Ctrl+Alt+D"
          },
          case model.shortcut {
            True -> ShortcutRelease
            False -> ShortcutBind
          },
        )
          |> glui.id("shortcut")
          |> glui.role("button")
          |> glui.label(case model.shortcut {
            True -> "Remove shortcut"
            False -> "Register Ctrl+Alt+D"
          })
          |> glui.tab_index(0),
        quiet("notify", "Send notification", Notify),
        quiet("link", "Visit gleam.run", Link),
      ])
        |> glui.label("System menu and notifications")
        |> glui.style([s.wrap(), s.gap(2)]),
      switch.switch(
        "lock",
        "Close protection",
        model.lock_close,
        False,
        LockClose,
      ),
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
      "preview" ->
        "You should see the desktop or other windows through the rounded corners."
      _ ->
        "This window uses the system title bar and remembers its own size and position."
    })
      |> glui.style([s.text_wrap()]),
    typography.text(support(model.display))
      |> glui.style([s.text_token("muted"), s.text_wrap()]),
    separator.separator(),
    switch.switch(
      "lock",
      "Close protection",
      model.lock_close,
      False,
      LockClose,
    ),
    quiet("child-close", "Close window", Close),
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
  |> glui.style([theme.dark(), ..theme.apply_palette(theme.neutral_dark())])
}
