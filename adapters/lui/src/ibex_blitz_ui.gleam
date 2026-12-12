import lui/component.{type Component}

/// Start Lui with the UI SDK binding for `ui:root` and `ui:slot` attributes.
/// Plain `ibex_blitz.start` does not bundle the SDK.
@external(javascript, "./ibex_blitz_ui_ffi.mjs", "start")
pub fn start(
  component: Component(props, model, msg, event),
  props: props,
) -> Nil
