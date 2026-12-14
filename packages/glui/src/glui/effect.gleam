import gleam/list
import glui/i18n

/// Recoverable filesystem, SQL, network, or desktop operation failures.
pub type Error {
  NotFound
  InvalidPath
  PermissionDenied
  Timeout
  Network(String)
  Io(String)
  Clipboard(String)
  InvalidRequest(String)
  AlreadyExists
  Database(String)
  Platform(String)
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

/// Manual returns the redirect response. SameOrigin and Follow take a
/// hop limit from 1 to 10. Neither permits HTTPS to HTTP redirects.
pub type RedirectPolicy {
  Manual
  SameOrigin(Int)
  Follow(Int)
}

pub type StreamFormat {
  Text
  Sse
}

pub type StreamEvent {
  StreamConnected(status: Int, headers: List(#(String, String)))
  StreamText(String)
  ServerEvent(id: String, event: String, data: String)
  StreamCompleted
  StreamFailed(Error)
}

/// Progress counts file bytes. `total` is -1 when the server reports no
/// reliable size, including when decoding changes the content length.
pub type TransferEvent {
  TransferProgress(transferred: Int, total: Int)
  TransferCompleted(status: Int, headers: List(#(String, String)), bytes: Int)
  TransferFailed(Error)
}

pub type Response {
  Response(status: Int, headers: List(#(String, String)), body: String)
}

/// A child of a sandbox directory. Directories report a size of zero;
/// regular files report bytes on disk.
pub type FileEntry {
  FileEntry(name: String, is_directory: Bool, size: Int)
}

/// A bound SQLite parameter or returned cell. SqlBlob uses standard base64.
pub type SqlValue {
  SqlNull
  SqlInt(Int)
  SqlFloat(Float)
  SqlText(String)
  SqlBlob(String)
}

/// A bounded read-only query page. Each row follows the order of `columns`.
pub type Page {
  Page(columns: List(String), rows: List(List(SqlValue)), has_more: Bool)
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
  Window(String, String)
  ListFiles(String, fn(Result(List(FileEntry), Error)) -> msg)
  CreateFile(String, String, fn(Result(Nil, Error)) -> msg)
  MakeDirectory(String, fn(Result(Nil, Error)) -> msg)
  RemoveDirectory(String, fn(Result(Nil, Error)) -> msg)
  DbExecute(String, String, List(SqlValue), fn(Result(Int, Error)) -> msg)
  DbQuery(
    String,
    String,
    List(SqlValue),
    fn(Result(List(List(SqlValue)), Error)) -> msg,
  )
  DbPage(String, String, Int, Int, fn(Result(Page, Error)) -> msg)
  Notify(String, String, fn(Result(Nil, Error)) -> msg)
  PickFile(fn(Result(String, Error)) -> msg)
  OpenLink(String, fn(Result(Nil, Error)) -> msg)
  Markdown(String, fn(Result(String, Error)) -> msg)
  Scope(String, Effect(msg))
  CancelScope(String)
  Host(String, String, String, fn(Result(String, Error)) -> msg)
  Sidecar(String, String, Int, fn(Result(String, Error)) -> msg)
  HttpWithRedirects(Request, RedirectPolicy, fn(Result(Response, Error)) -> msg)
  HttpStream(Request, RedirectPolicy, StreamFormat, fn(StreamEvent) -> msg)
  Download(Request, RedirectPolicy, String, Bool, fn(TransferEvent) -> msg)
  Upload(Request, RedirectPolicy, String, fn(TransferEvent) -> msg)
  ScrollTo(String, Int, Int)
  ScrollIntoView(String)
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

/// Run a component's effects under one path segment. Nested scopes compose.
pub fn scope(owner: String, effect: Effect(msg)) -> Effect(msg) {
  Scope(owner, effect)
}

/// Cancel pending work in this child scope and all its descendants.
/// Already committed writes cannot be undone.
pub fn cancel_scope(owner: String) -> Effect(msg) {
  CancelScope(owner)
}

/// Replace any pending effect with the same key in the current scope.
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

/// Scroll a native `s.scroll()` container with this ID to logical pixels `(x, y)`.
/// The root also scrolls by default unless clipped. Offsets clamp to the
/// laid-out range, which can be negative for reverse layouts. This does not
/// control `glui/data` virtual lists (`Viewport` or `VariableViewport`).
/// After layout and focus reveal, only the last scroll_to per ID runs.
pub fn scroll_to(id: String, x x: Int, y y: Int) -> Effect(msg) {
  ScrollTo(id, x, y)
}

/// Scroll native scrollable ancestors so the node with this ID is visible.
/// The node must be mounted and available in the current frame.
pub fn scroll_into_view(id: String) -> Effect(msg) {
  ScrollIntoView(id)
}

/// Send a text HTTP request with the `network` permission. HTTP statuses,
/// including redirects, return a Response; redirects are not followed.
pub fn http(
  request: Request,
  then: fn(Result(Response, Error)) -> msg,
) -> Effect(msg) {
  Http(request, then)
}

/// The request timeout covers all hops and the response body. Follow can
/// replay the body across origins, but strips Authorization, Proxy-Authorization,
/// Cookie and X-Api-Key when the origin changes.
pub fn http_with_redirects(
  request: Request,
  redirects: RedirectPolicy,
  on_response: fn(Result(Response, Error)) -> msg,
) -> Effect(msg) {
  HttpWithRedirects(request, redirects, on_response)
}

/// Stream a single response with the `network` permission. The timeout covers
/// connection and headers, then each idle read. This never reconnects.
/// A sequence continues after StreamCompleted or StreamFailed.
pub fn http_stream(
  request: Request,
  redirects: RedirectPolicy,
  format: StreamFormat,
  on_event: fn(StreamEvent) -> msg,
) -> Effect(msg) {
  HttpStream(request, redirects, format, on_event)
}

/// Save a 2xx response atomically under the app's files directory (256 MiB
/// maximum). Requires `network` and `filesystem`. Progress is coalesced.
pub fn download(
  request: Request,
  redirects: RedirectPolicy,
  destination: String,
  replace: Bool,
  on_event: fn(TransferEvent) -> msg,
) -> Effect(msg) {
  Download(request, redirects, destination, replace, on_event)
}

/// Send an app file (up to 256 MiB) instead of the request body. Requires
/// `network`, `filesystem`, and `Manual` redirects: files cannot be replayed.
/// Completion reports the HTTP status, including redirects and errors.
pub fn upload(
  request: Request,
  redirects: RedirectPolicy,
  source: String,
  on_event: fn(TransferEvent) -> msg,
) -> Effect(msg) {
  Upload(request, redirects, source, on_event)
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

/// Read system clipboard text. Requires `clipboard`.
pub fn read_clipboard(then: fn(Result(String, Error)) -> msg) -> Effect(msg) {
  ReadClipboard(then)
}

/// Replace system clipboard text. Requires `clipboard`.
pub fn write_clipboard(
  contents: String,
  then: fn(Result(Nil, Error)) -> msg,
) -> Effect(msg) {
  WriteClipboard(contents, then)
}

/// Submit a desktop command; use glui/window for typed constructors. Failures can
/// be received with `subscription.platform("window_error", handler)`.
pub fn window(command: String, data: String) -> Effect(msg) {
  Window(command, data)
}

/// List a sandbox directory (`""` for the root), directories first.
/// Hidden symlinks, special files, and unusable names are not returned.
pub fn list_files(
  path: String,
  then: fn(Result(List(FileEntry), Error)) -> msg,
) -> Effect(msg) {
  ListFiles(path, then)
}

/// Atomically create a text file without replacing an existing file.
pub fn create_file(
  path: String,
  contents: String,
  then: fn(Result(Nil, Error)) -> msg,
) -> Effect(msg) {
  CreateFile(path, contents, then)
}

/// Create a sandbox directory and any missing parents.
pub fn make_directory(
  path: String,
  then: fn(Result(Nil, Error)) -> msg,
) -> Effect(msg) {
  MakeDirectory(path, then)
}

/// Remove an empty, non-root sandbox directory.
pub fn remove_directory(
  path: String,
  then: fn(Result(Nil, Error)) -> msg,
) -> Effect(msg) {
  RemoveDirectory(path, then)
}

/// Commit a single SQL write statement to a named app database. `params` are
/// bound positionally. Returns the SQLite count of directly affected rows.
/// Use this for small local state. Each database is an embedded SQLite
/// snapshot limited to 16 MiB. A successful write replaces the whole image.
pub fn db_execute(
  database: String,
  sql: String,
  params: List(SqlValue),
  then: fn(Result(Int, Error)) -> msg,
) -> Effect(msg) {
  DbExecute(database, sql, params, then)
}

/// Run a single read-only SQLite statement with positional parameters.
/// The result must fit in 1024 rows and 2 MiB including cell overhead.
/// Use `db_page` for larger results.
pub fn db_query(
  database: String,
  sql: String,
  params: List(SqlValue),
  then: fn(Result(List(List(SqlValue)), Error)) -> msg,
) -> Effect(msg) {
  DbQuery(database, sql, params, then)
}

/// Page a single read-only SQLite statement. Use a stable ORDER BY for paging.
/// Each page is limited to 1024 rows and 2 MiB including column names and
/// cell overhead. Reduce `limit` if a page exceeds the byte budget.
pub fn db_page(
  database: String,
  sql: String,
  offset: Int,
  limit: Int,
  then: fn(Result(Page, Error)) -> msg,
) -> Effect(msg) {
  DbPage(database, sql, offset, limit, then)
}

/// Show a system notification. Requires `notifications`.
pub fn notify(
  title: String,
  message: String,
  then: fn(Result(Nil, Error)) -> msg,
) -> Effect(msg) {
  Notify(title, message, then)
}

/// Ask the system to pick a file. Requires `file_picker`; NotFound means
/// no file was selected. This does not grant access to the selected path.
pub fn pick_file(then: fn(Result(String, Error)) -> msg) -> Effect(msg) {
  PickFile(then)
}

/// Open an absolute HTTP(S) URL with the system handler. Requires `open_links`.
pub fn open_link(
  url: String,
  then: fn(Result(Nil, Error)) -> msg,
) -> Effect(msg) {
  OpenLink(url, then)
}

/// Parse CommonMark in the background and return JSON preview blocks. Does
/// not render HTML, fetch links or images, or require a system permission.
pub fn markdown(
  source: String,
  then: fn(Result(String, Error)) -> msg,
) -> Effect(msg) {
  Markdown(source, then)
}

/// Call a statically registered Rust operation. Requires explicit `host`.
/// Payload and reply are UTF-8 strings of at most 10 MiB each.
pub fn host(
  module: String,
  operation: String,
  payload: String,
  on_result: fn(Result(String, Error)) -> msg,
) -> Effect(msg) {
  Host(module, operation, payload, on_result)
}

/// Run a trusted helper from GLUI_SIDECAR_DIR. Requires explicit `sidecar`.
/// Use 1–64 ASCII letters, digits, underscores or hyphens and 1–120000 ms.
/// Input and output are UTF-8 on stdin and stdout, up to 10 MiB each.
pub fn sidecar(
  helper: String,
  input: String,
  timeout_ms: Int,
  on_result: fn(Result(String, Error)) -> msg,
) -> Effect(msg) {
  Sidecar(helper, input, timeout_ms, on_result)
}

/// Turn a recoverable failure into a short message suitable for display.
pub fn error_message(error: Error) -> String {
  error_message_localized(i18n.english(), error)
}

/// Translate built-in errors while preserving details supplied by the host.
pub fn error_message_for(locale: i18n.Locale, error: Error) -> String {
  error_message_localized(i18n.labels(locale), error)
}

pub fn error_message_localized(labels: i18n.Labels, error: Error) -> String {
  case error {
    NotFound -> labels.not_found
    InvalidPath -> labels.invalid_path
    PermissionDenied -> labels.permission_denied
    Timeout -> labels.timeout
    AlreadyExists -> labels.already_exists
    Network(message)
    | Io(message)
    | Clipboard(message)
    | InvalidRequest(message)
    | Database(message)
    | Platform(message) -> message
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
    Scope(owner, child) -> Scope(owner, map(child, transform))
    CancelScope(owner) -> CancelScope(owner)
    Cancel(key) -> Cancel(key)
    Send(message) -> Send(transform(message))
    After(milliseconds, message) -> After(milliseconds, transform(message))
    Focus(id) -> Focus(id)
    ScrollTo(id, x, y) -> ScrollTo(id, x, y)
    ScrollIntoView(id) -> ScrollIntoView(id)
    Http(request, then) -> Http(request, fn(result) { transform(then(result)) })
    HttpWithRedirects(request, redirects, then) ->
      HttpWithRedirects(request, redirects, fn(result) {
        transform(then(result))
      })
    HttpStream(request, redirects, format, then) ->
      HttpStream(request, redirects, format, fn(event) {
        transform(then(event))
      })
    Download(request, redirects, destination, replace, then) ->
      Download(request, redirects, destination, replace, fn(event) {
        transform(then(event))
      })
    Upload(request, redirects, source, then) ->
      Upload(request, redirects, source, fn(event) { transform(then(event)) })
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
    Window(command, data) -> Window(command, data)
    ListFiles(path, then) ->
      ListFiles(path, fn(result) { transform(then(result)) })
    CreateFile(path, contents, then) ->
      CreateFile(path, contents, fn(result) { transform(then(result)) })
    MakeDirectory(path, then) ->
      MakeDirectory(path, fn(result) { transform(then(result)) })
    RemoveDirectory(path, then) ->
      RemoveDirectory(path, fn(result) { transform(then(result)) })
    DbExecute(database, sql, params, then) ->
      DbExecute(database, sql, params, fn(result) { transform(then(result)) })
    DbQuery(database, sql, params, then) ->
      DbQuery(database, sql, params, fn(result) { transform(then(result)) })
    DbPage(database, sql, offset, limit, then) ->
      DbPage(database, sql, offset, limit, fn(result) {
        transform(then(result))
      })
    Notify(title, message, then) ->
      Notify(title, message, fn(result) { transform(then(result)) })
    PickFile(then) -> PickFile(fn(result) { transform(then(result)) })
    OpenLink(url, then) -> OpenLink(url, fn(result) { transform(then(result)) })
    Markdown(source, then) ->
      Markdown(source, fn(result) { transform(then(result)) })
    Host(module, operation, payload, then) ->
      Host(module, operation, payload, fn(result) { transform(then(result)) })
    Sidecar(helper, input, timeout_ms, then) ->
      Sidecar(helper, input, timeout_ms, fn(result) { transform(then(result)) })
  }
}
