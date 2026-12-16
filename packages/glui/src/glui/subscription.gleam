import gleam/list
import glui/effect
import glui/internal/sub.{
  Background, Batch, Close, Every, File, Focus, Frame, Host, Key, Keys, None,
  Open, Platform, Resize, Scope, Sse, Theme, WindowMessage,
}

pub type EventSource {
  EventSource(
    url: String,
    headers: List(#(String, String)),
    redirects: effect.RedirectPolicy,
    last_event_id: String,
    reconnect_ms: Int,
  )
}

pub type SseEvent {
  SseConnected(status: Int, headers: List(#(String, String)))
  SseMessage(id: String, event: String, data: String)
  SseReconnecting(after_ms: Int, error: effect.Error)
  SseStopped(effect.Error)
}

pub type HostEvent {
  Ready
  Data(BitArray)
  Gap(Int)
  End
  Failed(effect.Error)
}

pub type Subscription(msg) =
  sub.Subscription(msg, EventSource, SseEvent, HostEvent)

/// Keep one registered stream per key and scope until its source or config changes.
pub fn host(
  key: String,
  source: String,
  config: BitArray,
  then: fn(HostEvent) -> msg,
) -> Subscription(msg) {
  Host(key, source, config, then)
}

/// Keep one GET stream per key in this scope. Requires `network`.
/// Changing the source restarts it. Reconnects resume with Last-Event-ID;
/// retry delays are clamped to 250–60000 ms. HTTP 204 stops the stream.
pub fn sse(
  key: String,
  source: EventSource,
  on_event: fn(SseEvent) -> msg,
) -> Subscription(msg) {
  Sse(key, source, on_event)
}

pub fn none() -> Subscription(msg) {
  None
}

pub fn batch(subscriptions: List(Subscription(msg))) -> Subscription(msg) {
  Batch(subscriptions)
}

/// Keep timers and file baselines independent of sibling components.
pub fn scope(
  owner: String,
  subscription: Subscription(msg),
) -> Subscription(msg) {
  Scope(owner, subscription)
}

/// Receive the sender window ID and payload. See `window.on_message`.
pub fn window_message(
  channel: String,
  handler: fn(String, String) -> msg,
) -> Subscription(msg) {
  WindowMessage(channel, handler)
}

/// Receive Unix epoch milliseconds at the given interval.
/// Missed ticks are coalesced rather than replayed.
pub fn every(milliseconds: Int, then: fn(Int) -> msg) -> Subscription(msg) {
  Every(milliseconds, then)
}

/// Receive monotonic milliseconds before each redraw. Use differences between
/// samples for elapsed time; the origin is local to the window, not Unix time.
pub fn frame(on_frame: fn(Int) -> msg) -> Subscription(msg) {
  Frame(on_frame)
}

/// Watch an app-local file. Changes, creation, and removal emit the relative path.
/// Rapid changes may be coalesced.
pub fn file(path: String, then: fn(String) -> msg) -> Subscription(msg) {
  File(path, then)
}

/// Receive width and height in logical pixels.
pub fn resize(then: fn(Int, Int) -> msg) -> Subscription(msg) {
  Resize(then)
}

pub fn focus(then: fn(Bool) -> msg) -> Subscription(msg) {
  Focus(then)
}

/// Match the exact shortcut spelling, such as `Ctrl+s`.
pub fn key(shortcut: String, message: msg) -> Subscription(msg) {
  Key(shortcut, message)
}

pub fn keys(then: fn(String) -> msg) -> Subscription(msg) {
  Keys(then)
}

/// Receive True when the app goes into the background and False on return.
/// Desktop focus loss and gain count as background transitions.
pub fn background(then: fn(Bool) -> msg) -> Subscription(msg) {
  Background(then)
}

pub fn open(message: msg) -> Subscription(msg) {
  Open(message)
}

pub fn close(message: msg) -> Subscription(msg) {
  Close(message)
}

/// Receive `dark` or `light` when the platform appearance changes.
pub fn theme(then: fn(String) -> msg) -> Subscription(msg) {
  Theme(then)
}

/// Receive the text payload of a named desktop event. Some events require
/// declarations, for example `menu`, `tray`, `global-shortcut`, or `file_drop`.
pub fn platform(
  name: String,
  callback: fn(String) -> msg,
) -> Subscription(msg) {
  Platform(name, callback)
}

pub fn map(
  subscription: Subscription(a),
  transform: fn(a) -> b,
) -> Subscription(b) {
  case subscription {
    None -> None
    Batch(children) ->
      Batch(list.map(children, fn(child) { map(child, transform) }))
    Every(milliseconds, then) ->
      Every(milliseconds, fn(time) { transform(then(time)) })
    File(path, then) -> File(path, fn(path) { transform(then(path)) })
    Resize(then) -> Resize(fn(width, height) { transform(then(width, height)) })
    Focus(then) -> Focus(fn(focused) { transform(then(focused)) })
    Key(shortcut, message) -> Key(shortcut, transform(message))
    Keys(then) -> Keys(fn(key) { transform(then(key)) })
    Background(then) ->
      Background(fn(background) { transform(then(background)) })
    Open(message) -> Open(transform(message))
    Close(message) -> Close(transform(message))
    Theme(then) -> Theme(fn(theme) { transform(then(theme)) })
    Platform(name, then) -> Platform(name, fn(data) { transform(then(data)) })
    Frame(then) -> Frame(fn(time) { transform(then(time)) })
    Scope(owner, child) -> Scope(owner, map(child, transform))
    Host(key, source, config, then) ->
      Host(key, source, config, fn(event) { transform(then(event)) })
    Sse(key, source, then) ->
      Sse(key, source, fn(event) { transform(then(event)) })
    WindowMessage(channel, then) ->
      WindowMessage(channel, fn(sender, data) { transform(then(sender, data)) })
  }
}
