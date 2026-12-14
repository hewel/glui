import gleam/list
import gleam/string
import glui/json

pub type Task {
  Task(id: Int, title: String, done: Bool)
}

pub const key = "tasks.json"

pub const max_bytes = 65_536

pub const max_rows = 500

pub const max_title = 512

pub fn encode(items: List(Task), newest_first: Bool) -> String {
  let rows =
    list.map(items, fn(task) {
      json.Array([
        json.Int(task.id),
        json.String(task.title),
        json.Bool(task.done),
      ])
    })
  json.encode(
    json.Array([json.Int(1), json.Bool(newest_first), json.Array(rows)]),
  )
}

// The store is newest-first even when the view is reversed. A strictly
// descending sequence also excludes duplicate keys before mounting rows.
fn read_rows(
  rows: List(json.Value),
  ceiling: Int,
  acc: List(Task),
) -> Result(List(Task), Nil) {
  case rows {
    [] -> Ok(list.reverse(acc))
    [json.Array([json.Int(id), json.String(title), json.Bool(done)]), ..rest]
      if id > 0 && id < ceiling && title != ""
    ->
      case string.code_unit_size(title) <= max_title {
        True -> read_rows(rest, id, [Task(id, title, done), ..acc])
        False -> Error(Nil)
      }
    _ -> Error(Nil)
  }
}

pub fn decode(raw: String) -> Result(#(List(Task), Bool), Nil) {
  case string.code_unit_size(raw) <= max_bytes {
    False -> Error(Nil)
    True ->
      case json.parse(raw) {
        Ok(json.Array([json.Int(1), json.Bool(newest), json.Array(rows)])) ->
          case list.length(rows) <= max_rows {
            False -> Error(Nil)
            True ->
              case read_rows(rows, 9_007_199_254_740_991, []) {
                Ok(items) -> Ok(#(items, newest))
                Error(_) -> Error(Nil)
              }
          }
        _ -> Error(Nil)
      }
  }
}

pub fn import_titles(body: String) -> Result(List(String), String) {
  case string.code_unit_size(body) <= max_bytes {
    False -> Error("导入文件最大 64 KiB")
    True -> parse_titles(body)
  }
}

fn parse_titles(body: String) -> Result(List(String), String) {
  case json.parse(body) {
    Ok(json.Array([])) -> Error("列表里没有任务")
    Ok(json.Array(items)) ->
      case list.length(items) > 250 {
        True -> Error("单次最多导入 250 条任务")
        False ->
          list.try_map(items, fn(item) {
            case item {
              json.String(value) ->
                case string.trim(value) {
                  "" -> Error("任务名称不能为空")
                  title ->
                    case string.code_unit_size(title) <= max_title {
                      True -> Ok(title)
                      False -> Error("任务名称最大 512 字节")
                    }
                }
              _ -> Error("每条任务都需要是文本")
            }
          })
      }
    _ -> Error("需要 JSON 字符串数组，例如 [\"整理笔记\"]")
  }
}
