import gleam/int
import gleam/list
import gleam/string
import glui/style.{type Style}

pub type Attribute {
  Attribute(String, String)
}

pub type MotionPreference {
  RespectSystem
  ForceReduced
}

pub type Lifecycle(msg) {
  Shown(generation: Int, preference: MotionPreference)
  Leaving(
    generation: Int,
    preference: MotionPreference,
    on_complete: fn(Int) -> msg,
  )
}

pub type Node(msg) {
  Column(List(Node(msg)))
  Row(List(Node(msg)))
  Text(String)
  Button(String)
  OnClick(Node(msg), msg)
  Styled(Node(msg), List(Style))
  Input(String, String, fn(String) -> msg, msg)
  Keyed(List(#(String, fn() -> Node(msg))))
  Decorated(Node(msg), Attribute)
  Handle(Node(msg), String, Bool, fn(String) -> #(msg, Bool))
  Surface(String, String, BitArray)
  WithLifecycle(Node(msg), Lifecycle(msg))
}

pub fn lifecycle(node: Node(msg), binding: Lifecycle(msg)) -> Node(msg) {
  WithLifecycle(node, binding)
}

pub fn surface(kind: String, key: String, props: BitArray) -> Node(msg) {
  Surface(kind, key, props)
}

pub fn style(node: Node(msg), styles: List(Style)) -> Node(msg) {
  Styled(node, styles)
}

pub fn column(children: List(Node(msg))) -> Node(msg) {
  Column(children)
}

pub fn row(children: List(Node(msg))) -> Node(msg) {
  Row(children)
}

pub fn text(value: String) -> Node(msg) {
  Text(value)
}

/// Enable native selection and copy without making a text node editable.
pub fn selectable(node: Node(msg), enabled: Bool) -> Node(msg) {
  flag(node, "selectable", enabled)
}

pub type Inline {
  Bold
  Italic
  Underline
  Strikethrough
  Code
  Token(String)
  Rgba(Int)
}

pub type Span {
  Span(text: String, styles: List(Inline))
}

/// One wrapping, selectable paragraph. Use `Span("plain", [])` for plain text.
/// Up to 256 spans, 64 KiB of UTF-8 text and 32 KiB of metadata.
/// Use one color per span: a theme token or a packed `style.rgba` value.
pub fn rich_text(spans: List(Span)) -> Node(msg) {
  let content = case spans {
    [span] -> span.text
    _ -> spans |> list.map(fn(s) { s.text }) |> string.concat
  }
  let ranges = spans |> list.map(encode_span) |> string.concat
  attr(Text(content), "spans", "v1" <> ranges)
}

fn encode_span(span: Span) -> String {
  let styles =
    list.map(span.styles, fn(style) {
      case style {
        Bold -> ",b"
        Italic -> ",i"
        Underline -> ",u"
        Strikethrough -> ",s"
        Code -> ",m"
        Token(name) -> {
          case string.contains(name, ";") || string.contains(name, ",") {
            True -> ",@"
            False -> ",@" <> name
          }
        }
        Rgba(value) -> ",#" <> int.to_string(value)
      }
    })
  // Native glui strings use UTF-8 code units.
  ";"
  <> int.to_string(string.code_unit_size(span.text))
  <> string.concat(styles)
}

pub fn button(label: String) -> Node(msg) {
  Button(label)
}

pub fn on_click(node: Node(msg), message: msg) -> Node(msg) {
  OnClick(node, message)
}

pub fn input(
  value: String,
  placeholder hint: String,
  on_change change: fn(String) -> msg,
  submit submit: msg,
) -> Node(msg) {
  Input(value, hint, change, submit)
}

/// Keys must be unique among siblings. Defer rendering so unchanged rows can move intact.
pub fn keyed_list(
  items items: List(item),
  key key: fn(item) -> Int,
  render render: fn(item) -> Node(msg),
) -> Node(msg) {
  keyed_list_by(items, fn(item) { int.to_string(key(item)) }, render)
}

/// Like `keyed_list`, but uses exact string keys without hashing or parsing.
pub fn keyed_list_by(
  items items: List(item),
  key key: fn(item) -> String,
  render render: fn(item) -> Node(msg),
) -> Node(msg) {
  Keyed(list.map(items, fn(item) { #(key(item), fn() { render(item) }) }))
}

pub fn attr(node: Node(msg), key: String, value: String) -> Node(msg) {
  Decorated(node, Attribute(key, value))
}

pub fn id(node: Node(msg), value: String) -> Node(msg) {
  attr(node, "id", value)
}

pub fn role(node: Node(msg), value: String) -> Node(msg) {
  attr(node, "role", value)
}

pub fn labelled_by(node: Node(msg), ids: List(String)) -> Node(msg) {
  attr(node, "a11y_labelled_by", string.join(ids, " "))
}

pub fn described_by(node: Node(msg), ids: List(String)) -> Node(msg) {
  attr(node, "a11y_described_by", string.join(ids, " "))
}

pub fn controls(node: Node(msg), ids: List(String)) -> Node(msg) {
  attr(node, "a11y_controls", string.join(ids, " "))
}

pub fn active_descendant(node: Node(msg), id: String) -> Node(msg) {
  attr(node, "a11y_active_descendant", id)
}

pub type Popup {
  NoPopup
  MenuPopup
  ListboxPopup
  TreePopup
  GridPopup
  DialogPopup
}

pub fn has_popup(node: Node(msg), popup: Popup) -> Node(msg) {
  attr(node, "a11y_has_popup", case popup {
    NoPopup -> "none"
    MenuPopup -> "menu"
    ListboxPopup -> "listbox"
    TreePopup -> "tree"
    GridPopup -> "grid"
    DialogPopup -> "dialog"
  })
}

pub type Orientation {
  Horizontal
  Vertical
}

pub fn orientation(node: Node(msg), value: Orientation) -> Node(msg) {
  attr(node, "a11y_orientation", case value {
    Horizontal -> "horizontal"
    Vertical -> "vertical"
  })
}

/// One-based position of an item within its set.
pub fn pos_in_set(node: Node(msg), position: Int) -> Node(msg) {
  attr(node, "a11y_pos_in_set", int.to_string(position))
}

/// Set the total item count on the container, including offscreen items.
pub fn set_size(node: Node(msg), size: Int) -> Node(msg) {
  attr(node, "a11y_set_size", int.to_string(size))
}

pub fn expanded(node: Node(msg), value: Bool) -> Node(msg) {
  flag(node, "a11y_expanded", value)
}

/// Set ARIA live region politeness: "off", "polite", or "assertive".
pub fn a11y_live(node: Node(msg), politeness: String) -> Node(msg) {
  attr(node, "a11y_live", politeness)
}

/// Control whether screen readers announce the whole live region atomically.
pub fn a11y_atomic(node: Node(msg), atomic: Bool) -> Node(msg) {
  flag(node, "a11y_atomic", atomic)
}

/// Set ARIA sort direction on a column/row header: "ascending", "descending",
/// "other", or "none".
pub fn a11y_sort(node: Node(msg), direction: String) -> Node(msg) {
  attr(node, "a11y_sort", direction)
}

pub fn label(node: Node(msg), value: String) -> Node(msg) {
  attr(node, "label", value)
}

pub fn mode(node: Node(msg), value: String) -> Node(msg) {
  attr(node, "mode", value)
}

pub fn scope(node: Node(msg), value: String) -> Node(msg) {
  attr(node, "scope", value)
}

pub fn tab_index(node: Node(msg), value: Int) -> Node(msg) {
  attr(node, "tab_index", int.to_string(value))
}

fn flag(node: Node(msg), key: String, value: Bool) -> Node(msg) {
  attr(node, key, case value {
    True -> "true"
    False -> "false"
  })
}

/// Follow the group's unique tab stop when the focused item leaves tab order.
pub fn roving(node: Node(msg), enabled: Bool) -> Node(msg) {
  flag(node, "roving", enabled)
}

pub fn inert(node: Node(msg), enabled: Bool) -> Node(msg) {
  flag(node, "inert", enabled)
}

pub fn disabled(node: Node(msg), value: Bool) -> Node(msg) {
  flag(node, "disabled", value)
}

pub fn checked(node: Node(msg), value: Bool) -> Node(msg) {
  flag(node, "checked", value)
}

pub type CheckState {
  Unchecked
  Checked
  Mixed
}

fn encode_check_state(state: CheckState) -> String {
  case state {
    Unchecked -> "false"
    Checked -> "true"
    Mixed -> "mixed"
  }
}

pub fn checked_state(node: Node(msg), state: CheckState) -> Node(msg) {
  attr(node, "checked", encode_check_state(state))
}

pub fn pressed(node: Node(msg), state: CheckState) -> Node(msg) {
  attr(node, "pressed", encode_check_state(state))
}

pub fn selected(node: Node(msg), value: Bool) -> Node(msg) {
  flag(node, "selected", value)
}

pub fn invalid(node: Node(msg), value: Bool) -> Node(msg) {
  flag(node, "invalid", value)
}

pub fn focus(node: Node(msg), value: Bool) -> Node(msg) {
  flag(node, "focus", value)
}

pub fn modal(node: Node(msg), value: Bool) -> Node(msg) {
  flag(node, "modal", value)
}

/// Keep the window open if this condition is still true after close handlers
/// and pending storage callbacks, e.g. a save failed and needs a user decision.
pub fn prevent_close(node: Node(msg), value: Bool) -> Node(msg) {
  flag(node, "prevent_close", value)
}

/// Capture visits ancestors first. Returning True stops propagation and the default action.
pub fn listen(
  node: Node(msg),
  name: String,
  capture: Bool,
  handler: fn(String) -> #(msg, Bool),
) -> Node(msg) {
  Handle(node, name, capture, handler)
}

/// Listen only for exact key-down chords. Other keys keep their default behavior.
pub fn listen_keys(
  node: Node(msg),
  keys: List(String),
  handler: fn(String) -> #(msg, Bool),
) -> Node(msg) {
  case list.filter(keys, fn(key) { key != "" }) {
    [] -> node
    chords -> listen(node, "key_down:" <> string.join(chords, "|"), False, handler)
  }
}

pub fn on(
  node: Node(msg),
  name: String,
  handler: fn(String) -> msg,
) -> Node(msg) {
  listen(node, name, False, fn(data) { #(handler(data), False) })
}

/// Lift all events from a child view into its parent's message type.
pub fn map(node: Node(a), lift: fn(a) -> b) -> Node(b) {
  let child = fn(n) { map(n, lift) }
  case node {
    Column(nodes) -> Column(list.map(nodes, child))
    Row(nodes) -> Row(list.map(nodes, child))
    Text(value) -> Text(value)
    Button(value) -> Button(value)
    Surface(kind, key, props) -> Surface(kind, key, props)
    WithLifecycle(inner, Shown(g, pref)) ->
      WithLifecycle(child(inner), Shown(g, pref))
    WithLifecycle(inner, Leaving(g, pref, complete)) ->
      WithLifecycle(child(inner), Leaving(g, pref, fn(token) {
        lift(complete(token))
      }))
    OnClick(n, message) -> OnClick(child(n), lift(message))
    Styled(n, styles) -> Styled(child(n), styles)
    Input(value, hint, change, submit) ->
      Input(value, hint, fn(text) { lift(change(text)) }, lift(submit))
    Keyed(items) ->
      Keyed(
        list.map(items, fn(pair) {
          let #(key, render) = pair
          #(key, fn() { child(render()) })
        }),
      )
    Decorated(n, attribute) -> Decorated(child(n), attribute)
    Handle(n, name, capture, handler) ->
      Handle(child(n), name, capture, fn(data) {
        let #(msg, stop) = handler(data)
        #(lift(msg), stop)
      })
  }
}
