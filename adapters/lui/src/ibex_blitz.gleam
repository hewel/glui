import lui/component.{type Component}

/// Register a Lui root for the native Ibex+Blitz lifecycle. Call once from `main`.
///
/// Views support HTML elements, classes, inline CSS, attributes, and click,
/// input, and scroll handlers. Click has no pointer data; input supplies the
/// current string, and scroll supplies the vertical offset and viewport height.
/// DOM properties, SVG, document head, KeepAlive parking, pointer capture,
/// and event cancellation are unsupported. DOM mount hooks do not run.
/// Rendering flushes during native turns, not on a separate browser event loop.
@external(javascript, "./ibex_blitz_ffi.mjs", "start")
pub fn start(
  component: Component(props, model, msg, event),
  props: props,
) -> Nil
