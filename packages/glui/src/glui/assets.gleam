import glui
import glui/style as s

/// Outlined icons drawn by the runtime. They inherit the node's text color.
pub type Icon {
  Check
  CheckSmall
  ChevronUp
  ChevronLeft
  ArrowUp
  ArrowDown
  MoreHorizontal
  Settings
  Sliders
  Calendar
  Clock
  Palette
  Sparkles
  Copy
  Trash
  Edit
  ExternalLink
  Plus
  Close
  Search
  ChevronDown
  ChevronRight
  Menu
  Image
  Sun
  Moon
  Info
  Warning
  Circle
  Folder
  Download
  File
  Type
}

/// A resource locator for a file in the application's `priv/` directory.
/// Use a slash-separated relative path; the compiler bundles the file bytes.
pub fn path(relative_path: String) -> String {
  "asset:" <> relative_path
}

/// A PNG, JPEG, WebP or SVG from `priv/`. Loading is asynchronous and repeated
/// requests share a decoded asset. Keep the description short and meaningful.
pub fn image(relative_path: String, description: String) -> glui.Node(msg) {
  image_source(path(relative_path), description)
}

/// Render an already resolved image locator, such as the result of `path`.
pub fn image_source(source: String, description: String) -> glui.Node(msg) {
  glui.column([])
  |> glui.role("img")
  |> glui.label(description)
  |> glui.attr("image", source)
  |> glui.style([
    s.w_percent(100),
    s.aspect(30, 13),
    s.rounded_px(8),
    s.border_px_token(1, "border_subtle"),
  ])
}

/// Draw a built-in icon. Pass an empty description for a decorative icon next
/// to an existing label; otherwise the description is its accessible name.
pub fn icon(symbol: Icon, description: String) -> glui.Node(msg) {
  icon_by_name(icon_name(symbol), description)
}

/// Draw a built-in icon using its runtime name.
pub fn icon_by_name(name: String, description: String) -> glui.Node(msg) {
  glui.column([])
  |> glui.role(case description {
    "" -> "presentation"
    _ -> "img"
  })
  |> glui.label(description)
  |> glui.attr("image", "icon:" <> name)
  |> glui.style([s.w(5), s.h(5)])
}

/// Return the runtime name of a built-in icon.
pub fn icon_name(symbol: Icon) -> String {
  case symbol {
    Check -> "check"
    CheckSmall -> "check_small"
    ChevronUp -> "chevron_up"
    ChevronLeft -> "chevron_left"
    ArrowUp -> "arrow_up"
    ArrowDown -> "arrow_down"
    MoreHorizontal -> "more_horizontal"
    Settings -> "settings"
    Sliders -> "sliders"
    Calendar -> "calendar"
    Clock -> "clock"
    Palette -> "palette"
    Sparkles -> "sparkles"
    Copy -> "copy"
    Trash -> "trash"
    Edit -> "edit"
    ExternalLink -> "external_link"
    Plus -> "plus"
    Close -> "close"
    Search -> "search"
    ChevronDown -> "chevron_down"
    ChevronRight -> "chevron_right"
    Menu -> "menu"
    Image -> "image"
    Sun -> "sun"
    Moon -> "moon"
    Info -> "info"
    Warning -> "warning"
    Circle -> "circle"
    Folder -> "folder"
    Download -> "download"
    File -> "file"
    Type -> "type"
  }
}

/// Apply a bundled TTF or OTF to a node and its descendants. Missing files or
/// glyphs fall back to the inherited or system face.
pub fn font(node: glui.Node(msg), relative_path: String) -> glui.Node(msg) {
  glui.attr(node, "font", path(relative_path))
}

/// Select a system font by family name or a generic such as `monospace`.
pub fn family(node: glui.Node(msg), name: String) -> glui.Node(msg) {
  glui.attr(node, "font", name)
}
