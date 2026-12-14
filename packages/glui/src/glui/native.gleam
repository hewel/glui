//// Typed effects for sandbox navigation, SQLite, and system services.
//// Set `pub const permissions` in your entry module to grant only the
//// capabilities the app needs. Without a declaration, the legacy grants are
//// filesystem, network, and clipboard. An empty list grants none.

import glui/effect.{type Effect, type Error}

/// A child of the app's sandbox directory (`effect.FileEntry`).
pub type FileEntry =
  effect.FileEntry

/// A SQLite cell or bound parameter (`effect.SqlValue`).
pub type SqlValue =
  effect.SqlValue

/// Columns, rows, and a `has_more` flag (`effect.Page`).
pub type Page =
  effect.Page

/// List regular files and directories, directories first and sorted by name.
/// `""` is the sandbox root. Symlinks are not followed. Requires `filesystem`.
pub fn list_files(
  path: String,
  then: fn(Result(List(FileEntry), Error)) -> msg,
) -> Effect(msg) {
  effect.list_files(path, then)
}

/// Atomically create a new sandbox text file and its missing parent directories.
/// An existing file is never overwritten. Requires `filesystem`.
pub fn create_file(
  path: String,
  contents: String,
  then: fn(Result(Nil, Error)) -> msg,
) -> Effect(msg) {
  effect.create_file(path, contents, then)
}

/// Create a directory relative to the sandbox root. Missing parents are created;
/// an existing directory returns `AlreadyExists`. Requires `filesystem`.
pub fn make_directory(
  path: String,
  then: fn(Result(Nil, Error)) -> msg,
) -> Effect(msg) {
  effect.make_directory(path, then)
}

/// Remove a directory only if it is empty. Requires `filesystem`.
pub fn remove_directory(
  path: String,
  then: fn(Result(Nil, Error)) -> msg,
) -> Effect(msg) {
  effect.remove_directory(path, then)
}

/// Commit one SQLite write statement and return its affected row count.
/// Database names are a single path component. Bind values using `?` parameters
/// rather than interpolating data into SQL. Requires `database`.
pub fn db_execute(
  database: String,
  sql: String,
  params: List(SqlValue),
  then: fn(Result(Int, Error)) -> msg,
) -> Effect(msg) {
  effect.db_execute(database, sql, params, then)
}

/// Run one read-only statement with bound values. Queries over 1024 rows or
/// the byte limit return an error rather than truncating. Requires `database`.
pub fn db_query(
  database: String,
  sql: String,
  params: List(SqlValue),
  then: fn(Result(List(List(SqlValue)), Error)) -> msg,
) -> Effect(msg) {
  effect.db_query(database, sql, params, then)
}

/// Read a page of a single read-only statement, with offset 0–100000 and page
/// size 1–1024. Use ORDER BY for stable pages. Requires `database`.
pub fn db_page(
  database: String,
  sql: String,
  offset: Int,
  limit: Int,
  then: fn(Result(Page, Error)) -> msg,
) -> Effect(msg) {
  effect.db_page(database, sql, offset, limit, then)
}

/// Display the notification through the OS. Requires `notifications`.
pub fn notify(
  title: String,
  message: String,
  then: fn(Result(Nil, Error)) -> msg,
) -> Effect(msg) {
  effect.notify(title, message, then)
}

/// Show the system file picker. If a file is selected, return its path without
/// granting filesystem access to it. Requires `file_picker`.
pub fn pick_file(then: fn(Result(String, Error)) -> msg) -> Effect(msg) {
  effect.pick_file(then)
}

/// Open an HTTP or HTTPS link in the default browser. Requires `open_links`.
pub fn open_link(
  url: String,
  then: fn(Result(Nil, Error)) -> msg,
) -> Effect(msg) {
  effect.open_link(url, then)
}

/// Read text from the system clipboard. Requires `clipboard`.
pub fn read_clipboard(then: fn(Result(String, Error)) -> msg) -> Effect(msg) {
  effect.read_clipboard(then)
}

/// Write text to the system clipboard. Requires `clipboard`.
pub fn write_clipboard(
  contents: String,
  then: fn(Result(Nil, Error)) -> msg,
) -> Effect(msg) {
  effect.write_clipboard(contents, then)
}
