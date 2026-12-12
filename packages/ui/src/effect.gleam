import gleam/list

pub type Error {
  NotFound
  InvalidPath
  PermissionDenied
  Timeout
  Network(String)
  Io(String)
  Clipboard(String)
  InvalidRequest(String)
}

pub type Request {
  Request(
    method: String,
    url: String,
    headers: List(#(String, String)),
    body: String,
    timeout_ms: Int,
  )
}

pub type Response {
  Response(status: Int, headers: List(#(String, String)), body: String)
}

// Constructor order and arity are the native host ABI.
pub opaque type Effect(msg) {
  None
  Batch(List(Effect(msg)))
  Sequence(List(Effect(msg)))
  Named(String, Effect(msg))
  Cancel(String)
  Send(msg)
  After(Int, msg)
  Focus(String)
  Http(Request, fn(Result(Response, Error)) -> msg)
  Read(String, fn(Result(String, Error)) -> msg)
  Persist(String, String, fn(Result(Nil, Error)) -> msg)
  Remove(String, fn(Result(Nil, Error)) -> msg)
  ReadFile(String, fn(Result(String, Error)) -> msg)
  WriteFile(String, String, fn(Result(Nil, Error)) -> msg)
  RemoveFile(String, fn(Result(Nil, Error)) -> msg)
  ReadClipboard(fn(Result(String, Error)) -> msg)
  WriteClipboard(String, fn(Result(Nil, Error)) -> msg)
}

pub fn none() -> Effect(msg) {
  None
}

/// Run effects concurrently; their messages can arrive in any order.
pub fn batch(effects: List(Effect(msg))) -> Effect(msg) {
  Batch(effects)
}

/// Start each effect after the preceding one completes, including its callback.
/// An error is delivered to its callback and does not stop the sequence.
pub fn sequence(effects: List(Effect(msg))) -> Effect(msg) {
  Sequence(effects)
}

/// Replace any pending effect with the same key. Choose keys unique to your feature.
pub fn named(key: String, effect: Effect(msg)) -> Effect(msg) {
  Named(key, effect)
}

/// Stop pending messages and not-yet-started work under this key.
/// Work already in progress may still finish, e.g. a write cannot be undone.
pub fn cancel(key: String) -> Effect(msg) {
  Cancel(key)
}

pub fn send(message: msg) -> Effect(msg) {
  Send(message)
}

pub fn after(milliseconds: Int, message: msg) -> Effect(msg) {
  After(milliseconds, message)
}

/// Request keyboard focus for the control with this ID in the rendered UI.
pub fn focus(id: String) -> Effect(msg) {
  Focus(id)
}

/// Send a text HTTP request. All HTTP status codes return a Response; transport,
/// timeout, and decoding failures return an Error.
pub fn http(
  request: Request,
  then: fn(Result(Response, Error)) -> msg,
) -> Effect(msg) {
  Http(request, then)
}

pub fn read(
  key: String,
  then: fn(Result(String, Error)) -> msg,
) -> Effect(msg) {
  Read(key, then)
}

/// Atomically replace an app-local string. Keys are single path components.
pub fn persist(
  key: String,
  contents: String,
  then: fn(Result(Nil, Error)) -> msg,
) -> Effect(msg) {
  Persist(key, contents, then)
}

pub fn remove(key: String, then: fn(Result(Nil, Error)) -> msg) -> Effect(msg) {
  Remove(key, then)
}

/// File paths are relative to this app's files directory, without symlinks.
pub fn read_file(
  path: String,
  then: fn(Result(String, Error)) -> msg,
) -> Effect(msg) {
  ReadFile(path, then)
}

/// Atomically write a text file, creating missing parent directories.
pub fn write_file(
  path: String,
  contents: String,
  then: fn(Result(Nil, Error)) -> msg,
) -> Effect(msg) {
  WriteFile(path, contents, then)
}

pub fn remove_file(
  path: String,
  then: fn(Result(Nil, Error)) -> msg,
) -> Effect(msg) {
  RemoveFile(path, then)
}

pub fn read_clipboard(then: fn(Result(String, Error)) -> msg) -> Effect(msg) {
  ReadClipboard(then)
}

pub fn write_clipboard(
  contents: String,
  then: fn(Result(Nil, Error)) -> msg,
) -> Effect(msg) {
  WriteClipboard(contents, then)
}

pub fn error_message(error: Error) -> String {
  case error {
    NotFound -> "Not found"
    InvalidPath -> "Invalid path"
    PermissionDenied -> "Permission denied"
    Timeout -> "Request timed out"
    Network(message)
    | Io(message)
    | Clipboard(message)
    | InvalidRequest(message) -> message
  }
}

pub fn map(effect: Effect(a), transform: fn(a) -> b) -> Effect(b) {
  case effect {
    None -> None
    Batch(children) ->
      Batch(list.map(children, fn(child) { map(child, transform) }))
    Sequence(children) ->
      Sequence(list.map(children, fn(child) { map(child, transform) }))
    Named(key, child) -> Named(key, map(child, transform))
    Cancel(key) -> Cancel(key)
    Send(message) -> Send(transform(message))
    After(milliseconds, message) -> After(milliseconds, transform(message))
    Focus(id) -> Focus(id)
    Http(request, then) -> Http(request, fn(result) { transform(then(result)) })
    Read(key, then) -> Read(key, fn(result) { transform(then(result)) })
    Persist(key, contents, then) ->
      Persist(key, contents, fn(result) { transform(then(result)) })
    Remove(key, then) -> Remove(key, fn(result) { transform(then(result)) })
    ReadFile(path, then) ->
      ReadFile(path, fn(result) { transform(then(result)) })
    WriteFile(path, contents, then) ->
      WriteFile(path, contents, fn(result) { transform(then(result)) })
    RemoveFile(path, then) ->
      RemoveFile(path, fn(result) { transform(then(result)) })
    ReadClipboard(then) -> ReadClipboard(fn(result) { transform(then(result)) })
    WriteClipboard(contents, then) ->
      WriteClipboard(contents, fn(result) { transform(then(result)) })
  }
}
