import gleam/dict.{type Dict}
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/result
import gleam/string

pub type Item {
  Item(id: String, label: String, disabled: Bool)
}

pub type Error {
  EmptyId
  DuplicateId(String)
}

pub opaque type Collection {
  Collection(items: List(Item), index: Dict(String, #(Item, Int)))
}

pub fn new(items: List(Item)) -> Result(Collection, Error) {
  use index <- result.try(list.try_fold(items, dict.new(), insert))
  Ok(Collection(items, index))
}

fn insert(index: Dict(String, #(Item, Int)), item: Item) {
  case string.trim(item.id), dict.has_key(index, item.id) {
    "", _ -> Error(EmptyId)
    _, True -> Error(DuplicateId(item.id))
    _, False -> Ok(dict.insert(index, item.id, #(item, dict.size(index) + 1)))
  }
}

/// Keeps the first item for each nonblank ID, preserving input order.
pub fn from_items(items: List(Item)) -> Collection {
  let #(index, kept) =
    list.fold(items, #(dict.new(), []), fn(acc, item) {
      case insert(acc.0, item) {
        Ok(index) -> #(index, [item, ..acc.1])
        Error(_) -> acc
      }
    })
  Collection(list.reverse(kept), index)
}

pub fn items(collection: Collection) -> List(Item) {
  collection.items
}

pub fn enabled(collection: Collection) -> List(Item) {
  list.filter(collection.items, fn(item) { !item.disabled })
}

pub fn enabled_ids(collection: Collection) -> List(String) {
  list.filter_map(collection.items, fn(item) {
    case item.disabled {
      True -> Error(Nil)
      False -> Ok(item.id)
    }
  })
}

pub fn get(collection: Collection, id: String) -> Option(Item) {
  case dict.get(collection.index, id) {
    Ok(#(item, _)) -> Some(item)
    Error(_) -> None
  }
}

pub fn is_enabled(collection: Collection, id: String) -> Bool {
  case get(collection, id) {
    Some(item) -> !item.disabled
    None -> False
  }
}

pub fn size(collection: Collection) -> Int {
  dict.size(collection.index)
}

/// One-based position in the full set, including disabled items.
pub fn position(collection: Collection, id: String) -> Option(Int) {
  case dict.get(collection.index, id) {
    Ok(#(_, position)) -> Some(position)
    Error(_) -> None
  }
}

pub fn reconcile(
  collection: Collection,
  active: Option(String),
) -> Option(String) {
  case active |> option.map(is_enabled(collection, _)) {
    Some(True) -> active
    _ ->
      case list.find(collection.items, fn(item) { !item.disabled }) {
        Ok(item) -> Some(item.id)
        Error(_) -> None
      }
  }
}
