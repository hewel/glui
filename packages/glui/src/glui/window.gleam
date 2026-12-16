//// Native window chrome, display information and desktop integration.

import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import glui
import glui/effect.{type Effect}
import glui/json
import glui/subscription.{type Subscription}

/// A desktop event contained malformed JSON or an unexpected payload.
pub type DecodeError {
  MalformedJson(String)
  InvalidResponse
}

/// A native action. IDs are unique within a menu or tray and use the same characters as window IDs.
pub type MenuItem {
  MenuItem(id: String, label: String, enabled: Bool)
}

/// A named top-level menu section.
pub type Menu {
  Menu(label: String, items: List(MenuItem))
}

/// Display hardware metrics. Coordinates and current mode can be absent on some desktops.
pub type Monitor {
  Monitor(
    name: Option(String),
    x: Option(Int),
    y: Option(Int),
    width: Option(Int),
    height: Option(Int),
    scale: Float,
    refresh_millihertz: Option(Int),
  )
}

/// Current window metrics in physical pixels, plus the effective logical scale.
pub type Display {
  Display(
    scale: Float,
    physical_width: Int,
    physical_height: Int,
    x: Option(Int),
    y: Option(Int),
    position_supported: Bool,
    mode: String,
    monitor: Option(Monitor),
  )
}

/// The system's effective binding for a requested global shortcut ID.
pub type Shortcut {
  Shortcut(id: String, trigger: String)
}

/// A failed shortcut registration. The ID is empty if it could not be read.
pub type ShortcutError {
  ShortcutError(operation: String, id: String, code: String, message: String)
}

/// Set the root node's native chrome. Transparent windows require an
/// alpha-capable compositor and renderer; X11 selects transparency at creation.
/// Placement restores the saved size, position (where exposed), and window mode
/// per application and window ID. A minimized window opens unminimized.
pub fn configure(
  root: glui.Node(msg),
  decorated decorations: Bool,
  transparent alpha: Bool,
  persist_placement persist: Bool,
) -> glui.Node(msg) {
  root
  |> glui.attr("decorations", flag(decorations))
  |> glui.attr("transparent", flag(alpha))
  |> glui.attr("window_persist", flag(persist))
}

/// Mark a non-interactive part of a borderless window as a native titlebar:
/// drag to move, double-click to toggle maximization. Interactive children keep
/// their normal pointer behavior.
pub fn drag_region(node: glui.Node(msg)) -> glui.Node(msg) {
  glui.attr(node, "drag_region", "true")
}

/// Open another native window with a fresh model. Its ID is delivered to
/// `on_id`. Reusing an open ID asks the desktop to activate that window instead.
/// IDs are 1–64 ASCII letters, digits, hyphens, or underscores; `main` is reserved.
pub fn open(id: String) -> Effect(msg) {
  effect.window("open", id)
}

/// Send text to an open window, including `main`. Channel names follow the
/// same rules as window IDs. Invalid addresses and closed targets reach `on_error`.
pub fn send(target: String, channel: String, payload: String) -> Effect(msg) {
  effect.window(
    "send",
    json.encode(
      json.Array([
        json.String(target),
        json.String(channel),
        json.String(payload),
      ]),
    ),
  )
}

/// Receive the sender's window ID and the payload on this channel.
pub fn on_message(
  channel: String,
  handler: fn(String, String) -> msg,
) -> Subscription(msg) {
  subscription.window_message(channel, handler)
}

/// Request closing this window. Its regular close subscription and close veto run.
pub fn close() -> Effect(msg) {
  effect.window("close", "")
}

/// Request closing an open window by ID, with the same close semantics as its own button.
pub fn close_window(id: String) -> Effect(msg) {
  effect.window("close", id)
}

/// Ask the desktop to activate an existing window. Wayland delegates activation to the shell.
pub fn focus_window(id: String) -> Effect(msg) {
  effect.window("focus", id)
}

/// Set the title visible in the operating system's window switcher and title bar.
pub fn set_title(title: String) -> Effect(msg) {
  effect.window("title", title)
}

/// Minimize the current window to the desktop shell.
pub fn minimize() -> Effect(msg) {
  effect.window("minimize", "")
}

/// Maximize the current window without entering fullscreen.
pub fn maximize() -> Effect(msg) {
  effect.window("maximize", "")
}

/// Switch between the maximized and restored sizes of the current window.
pub fn toggle_maximize() -> Effect(msg) {
  effect.window("toggle_maximize", "")
}

/// Leave fullscreen, unmaximize, or unminimize the current window. On Wayland
/// only the shell may unminimize a window.
pub fn restore() -> Effect(msg) {
  effect.window("restore", "")
}

/// Enter or leave borderless fullscreen on the current display.
pub fn fullscreen(enabled: Bool) -> Effect(msg) {
  effect.window("fullscreen", flag(enabled))
}

/// Ask for the system's known displays. Results arrive through `on_displays`.
pub fn query_displays() -> Effect(msg) {
  effect.window("displays", "")
}

/// Install a native window menu on Windows or macOS. Linux applications can use
/// an in-window or system tray menu. Requires `menu`; errors reach `on_error`.
pub fn set_menu(menu: List(Menu)) -> Effect(msg) {
  effect.window("menu.set", json.encode(json.Array(list.map(menu, section))))
}

/// Remove this window's native menu. Requires `menu`.
pub fn clear_menu() -> Effect(msg) {
  effect.window("menu.clear", "")
}

/// Install or replace this window's native system tray menu. A supported
/// desktop tray host is required on Linux. Requires `tray`.
pub fn set_tray(title: String, items: List(MenuItem)) -> Effect(msg) {
  effect.window(
    "tray.set",
    json.encode(
      json.Object([
        #("title", json.String(title)),
        #("items", menu_items(items)),
      ]),
    ),
  )
}

/// Remove this window's native tray icon and menu. Requires `tray`.
pub fn clear_tray() -> Effect(msg) {
  effect.window("tray.clear", "")
}

/// Register an accelerator even when the app is unfocused. For example,
/// `Ctrl+Alt+D`. Wayland may ask the user to accept or choose an accelerator;
/// `on_shortcut_registered` reports the actual binding. Requires `global-shortcut`.
pub fn register_shortcut(
  id: String,
  description: String,
  accelerator: String,
) -> Effect(msg) {
  effect.window(
    "shortcut.register",
    json.encode(
      json.Object([
        #("id", json.String(id)),
        #("description", json.String(description)),
        #("accelerator", json.String(accelerator)),
      ]),
    ),
  )
}

/// Release a registered accelerator or cancel its pending portal request.
/// Requires `global-shortcut`. Closing the window also releases its bindings.
pub fn unregister_shortcut(id: String) -> Effect(msg) {
  effect.window("shortcut.unregister", id)
}

/// Receive this model's stable window ID (`main` or the ID passed to `open`).
pub fn on_id(callback: fn(String) -> msg) -> Subscription(msg) {
  subscription.platform("window_id", callback)
}

/// Receive the ID of a window successfully opened or raised by this window.
pub fn on_opened(callback: fn(String) -> msg) -> Subscription(msg) {
  subscription.platform("window_opened", callback)
}

/// Observe the window's physical surface, display scale, and mode changes.
/// `position_supported` is false where the compositor controls placement.
pub fn on_display(
  callback: fn(Result(Display, DecodeError)) -> msg,
) -> Subscription(msg) {
  subscription.platform("display", fn(data) {
    callback(parse(data, parse_display))
  })
}

/// Receive the display list requested with `query_displays`.
pub fn on_displays(
  callback: fn(Result(List(Monitor), DecodeError)) -> msg,
) -> Subscription(msg) {
  subscription.platform("displays", fn(data) {
    callback(parse(data, decode_monitors))
  })
}

/// Receive one payload per accepted drop, with its local UTF-8 file paths in order.
/// Only paths are provided; this does not grant filesystem access. Requires `file_drop`.
pub fn on_file_drop(
  callback: fn(Result(List(String), DecodeError)) -> msg,
) -> Subscription(msg) {
  subscription.platform("file_drop", fn(data) {
    callback(parse(data, decode_paths))
  })
}

/// Receive a native window menu action by item ID. Requires `menu`.
pub fn on_menu(callback: fn(String) -> msg) -> Subscription(msg) {
  subscription.platform("menu", callback)
}

/// Receive a native tray menu action by item ID. Requires `tray`.
pub fn on_tray(callback: fn(String) -> msg) -> Subscription(msg) {
  subscription.platform("tray", callback)
}

/// Receive a global shortcut activation by its registered ID. Requires `global-shortcut`.
pub fn on_shortcut(callback: fn(String) -> msg) -> Subscription(msg) {
  subscription.platform("global_shortcut", callback)
}

/// Receive an acknowledgement of the effective accelerator chosen by the system.
pub fn on_shortcut_registered(
  callback: fn(Result(Shortcut, DecodeError)) -> msg,
) -> Subscription(msg) {
  subscription.platform("shortcut_registered", fn(data) {
    callback(parse(data, parse_shortcut))
  })
}

/// Correlate registration failures by ID. These also reach `on_error`.
pub fn on_shortcut_error(
  callback: fn(Result(ShortcutError, DecodeError)) -> msg,
) -> Subscription(msg) {
  subscription.platform("shortcut_error", fn(data) {
    callback(parse(data, parse_shortcut_error))
  })
}

/// Receive permission, availability, or command failures from the desktop host.
pub fn on_error(callback: fn(String) -> msg) -> Subscription(msg) {
  subscription.platform("window_error", callback)
}

fn section(menu: Menu) -> json.Value {
  let Menu(label, items) = menu
  json.Object([#("label", json.String(label)), #("items", menu_items(items))])
}

fn menu_items(items: List(MenuItem)) -> json.Value {
  json.Array(
    list.map(items, fn(item) {
      let MenuItem(id, label, enabled) = item
      json.Object([
        #("id", json.String(id)),
        #("label", json.String(label)),
        #("enabled", json.Bool(enabled)),
      ])
    }),
  )
}

fn flag(value: Bool) -> String {
  case value {
    True -> "true"
    False -> "false"
  }
}

fn parse(
  data: String,
  decode: fn(json.Value) -> Result(a, Nil),
) -> Result(a, DecodeError) {
  case json.parse(data) {
    Ok(value) ->
      case decode(value) {
        Ok(result) -> Ok(result)
        Error(_) -> Error(InvalidResponse)
      }
    Error(reason) -> Error(MalformedJson(reason))
  }
}

fn parse_display(value: json.Value) -> Result(Display, Nil) {
  use scale <- then(field(value, "scale", float_value))
  use width <- then(field(value, "width", json.as_int))
  use height <- then(field(value, "height", json.as_int))
  use positioned <- then(field(value, "position_supported", json.as_bool))
  use mode <- then(field(value, "mode", json.as_string))
  use x <- then(optional(value, "x", json.as_int))
  use y <- then(optional(value, "y", json.as_int))
  use monitor <- then(optional(value, "monitor", parse_monitor))
  Ok(Display(scale, width, height, x, y, positioned, mode, monitor))
}

fn parse_monitor(value: json.Value) -> Result(Monitor, Nil) {
  use scale <- then(field(value, "scale", float_value))
  use name <- then(optional(value, "name", json.as_string))
  use x <- then(optional(value, "x", json.as_int))
  use y <- then(optional(value, "y", json.as_int))
  use width <- then(optional(value, "width", json.as_int))
  use height <- then(optional(value, "height", json.as_int))
  use refresh <- then(optional(value, "refresh_millihertz", json.as_int))
  Ok(Monitor(name, x, y, width, height, scale, refresh))
}

fn parse_shortcut(value: json.Value) -> Result(Shortcut, Nil) {
  use id <- then(field(value, "id", json.as_string))
  use trigger <- then(field(value, "trigger", json.as_string))
  Ok(Shortcut(id, trigger))
}

fn parse_shortcut_error(value: json.Value) -> Result(ShortcutError, Nil) {
  use operation <- then(field(value, "operation", json.as_string))
  use id <- then(field(value, "id", json.as_string))
  use code <- then(field(value, "code", json.as_string))
  use message <- then(field(value, "message", json.as_string))
  Ok(ShortcutError(operation, id, code, message))
}

fn decode_monitors(value: json.Value) -> Result(List(Monitor), Nil) {
  use values <- then(json.as_array(value))
  list.try_map(values, parse_monitor)
}

fn decode_paths(value: json.Value) -> Result(List(String), Nil) {
  use values <- then(json.as_array(value))
  list.try_map(values, json.as_string)
}

fn field(
  value: json.Value,
  name: String,
  decode: fn(json.Value) -> Result(a, Nil),
) -> Result(a, Nil) {
  use member <- then(json.get(value, name))
  decode(member)
}

fn optional(
  value: json.Value,
  name: String,
  decode: fn(json.Value) -> Result(a, Nil),
) -> Result(Option(a), Nil) {
  case json.get(value, name) {
    Error(_) | Ok(json.Null) -> Ok(None)
    Ok(member) -> {
      use decoded <- then(decode(member))
      Ok(Some(decoded))
    }
  }
}

fn float_value(value: json.Value) -> Result(Float, Nil) {
  case value {
    json.Float(number) -> Ok(number)
    json.Int(number) -> Ok(int.to_float(number))
    _ -> Error(Nil)
  }
}

fn then(result: Result(a, e), next: fn(a) -> Result(b, e)) -> Result(b, e) {
  case result {
    Ok(value) -> next(value)
    Error(error) -> Error(error)
  }
}
