import glui
import glui/components

/// Outlined icons drawn by the runtime. They inherit the node's text color.
pub type Icon {
  Check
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
  components.image(path(relative_path), description)
}

/// Draw a built-in icon. Pass an empty description for a decorative icon next
/// to an existing label; otherwise the description is its accessible name.
pub fn icon(symbol: Icon, description: String) -> glui.Node(msg) {
  components.icon(icon_name(symbol), description)
}

/// Return a name accepted by `glui/components.icon` and `icon_button`.
pub fn icon_name(symbol: Icon) -> String {
  case symbol {
    Check -> "check"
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
