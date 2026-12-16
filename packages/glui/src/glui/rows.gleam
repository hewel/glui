import gleam/list

/// A repeatable field keeps its key when siblings are added or removed.
pub type Row(value) {
  Row(key: Int, value: value)
}

/// Ordered repeatable fields, with keys allocated monotonically within the form.
pub opaque type Rows(value) {
  Rows(items: List(Row(value)), next: Int)
}

/// Give initial fields stable keys in display order.
pub fn new(initial: List(value)) -> Rows(value) {
  Rows(
    list.index_map(initial, fn(value, key) { Row(key, value) }),
    list.length(initial),
  )
}

/// Read the rows in display order.
pub fn items(rows: Rows(value)) -> List(Row(value)) {
  rows.items
}

/// Append one field and return its key, for example to focus a new editor.
pub fn append(rows: Rows(value), value: value) -> #(Rows(value), Int) {
  let key = rows.next
  #(Rows(list.append(rows.items, [Row(key, value)]), key + 1), key)
}

/// Set the value of an existing row. A stale key leaves the form unchanged.
pub fn set(rows: Rows(value), key: Int, value: value) -> Rows(value) {
  Rows(
    ..rows,
    items: list.map(rows.items, fn(row) {
      case row.key == key {
        True -> Row(key, value)
        False -> row
      }
    }),
  )
}

/// Remove a row by key without renumbering any of its siblings.
pub fn remove(rows: Rows(value), key: Int) -> Rows(value) {
  Rows(..rows, items: list.filter(rows.items, fn(row) { row.key != key }))
}
