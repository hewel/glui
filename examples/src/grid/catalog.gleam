//// The demonstration archive is an indexed source, not 100,000 stored rows.

import gleam/int
import gleam/option.{type Option, None, Some}
import gleam/string
import glui/data

/// Total number of records in the indexed archive.
pub const total = 100_000

const batch_count = 1000

const batch_size = 100

/// One materialized archive record, identified by its source index.
pub type Record {
  Record(index: Int, code: String, title: String, batch: String, reviewed: Bool)
}

/// Resolve a display rank to stable source identity without loading a record.
/// Closed-form ordering keeps distant jumps independent of catalog size.
pub fn index_at(rank: Int, sort: Option(data.Sort)) -> Int {
  case sort {
    Some(data.Sort("batch", direction)) -> {
      let group = rank / batch_size
      let group = case direction {
        data.Ascending -> group
        data.Descending -> batch_count - 1 - group
      }
      // 973 is the inverse of 37 modulo 1000. Recover the first record
      // in the batch, then visit ties in stable identifier order.
      let first = { { group + batch_count - 17 } * 973 } % batch_count
      first + { rank % batch_size } * batch_count
    }
    Some(data.Sort("number", data.Descending)) -> total - 1 - rank
    Some(_) | None -> rank
  }
}

/// Load a single record at a display rank.
pub fn at(rank: Int, sort: Option(data.Sort)) -> Record {
  let index = index_at(rank, sort)
  let title = case index % 6 {
    0 -> "河岸普查卷宗"
    1 -> "街区建筑图纸"
    2 -> "公共设施登记册"
    3 -> "市政工程日志"
    4 -> "交通节点测绘图"
    _ -> "园林养护记录"
  }
  let group = { index * 37 + 17 } % batch_count
  Record(
    index,
    identifier(index),
    title,
    "B-" <> string.pad_start(int.to_string(group + 1), 4, "0"),
    index % 5 != 1,
  )
}

fn identifier(index: Int) -> String {
  "DA-" <> string.pad_start(int.to_string(index + 1), 6, "0")
}
