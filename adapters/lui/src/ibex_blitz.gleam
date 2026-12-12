import gleam/option.{type Option}
import lui/component.{type Component}
import lui/html
import lui/view.{type EventPayload, type Node}

/// Register a Lui root for the native Ibex+Blitz lifecycle. Call once from `main`.
///
/// Views support HTML elements, attributes, inline CSS, and controlled form
/// properties. Native handlers receive click and pointer, keyboard, focus,
/// input, checkbox/radio change, and scroll payloads. Programmatic clicks
/// without coordinates receive `EmptyPayload`. `view.EventOptions` controls
/// cancellation and pointer capture.
///
/// SVG, document head, modal dialogs, drag/drop, and KeepAlive parking are
/// unsupported. DOM mount hooks do not run. Rendering flushes during native turns.
@external(javascript, "./ibex_blitz_ffi.mjs", "start")
pub fn start(
  component: Component(props, model, msg, event),
  props: props,
) -> Nil

/// Set `data-<name>` to the lowercase string "true" or "false".
pub fn data_bool(node: Node(msg), name: String, value: Bool) -> Node(msg) {
  html.data(node, name, bool_token(value))
}

/// Set `aria-<name>` to the lowercase string "true" or "false", never omit it.
/// For HTML presence booleans, use `view.with_bool_attr` instead.
pub fn aria_bool(node: Node(msg), name: String, value: Bool) -> Node(msg) {
  html.aria(node, name, bool_token(value))
}

fn bool_token(value: Bool) -> String {
  case value {
    True -> "true"
    False -> "false"
  }
}

/// Offset coordinates for a native `PointerPayload`, including click events.
/// Returns `None` for other payloads or pointer payloads from non-native hosts.
@external(javascript, "./ibex_blitz_ffi.mjs", "pointer_offset")
pub fn pointer_offset(payload: EventPayload) -> Option(#(Float, Float))
