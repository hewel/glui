//// A repeating set of survey types gives every record a stable source ID.
//// Search indexes five titles, not the 100,000 records they describe.

import gleam/int
import gleam/list
import gleam/string
import glui/data

const titles = [
  "Bridge inspection", "Coastal survey", "Forest inventory", "River survey",
  "Street inventory",
]

const rounds = 20_000

pub opaque type Index {
  Index(matches: List(#(Int, String)), size: Int)
}

pub type Record {
  Record(code: String, title: String, round: Int, district: String)
}

pub fn search(query: String) -> Index {
  let term = string.lowercase(string.trim(query))
  let matches =
    titles
    |> list.index_map(fn(title, i) { #(i, title) })
    |> list.filter(fn(pair) { string.contains(string.lowercase(pair.1), term) })
  Index(matches, list.length(matches))
}

pub fn count(index: Index) -> Int {
  index.size * rounds
}

/// Resolve only the requested rank. Sorting by title groups rounds together;
/// sorting by ID interleaves the titles in their original order.
pub fn at(index: Index, sort: data.Sort, rank: Int) -> Record {
  let #(slot, round) = case sort {
    data.Sort("title", data.Ascending) -> #(rank / rounds, rank % rounds)
    data.Sort("title", data.Descending) -> #(
      index.size - 1 - rank / rounds,
      rank % rounds,
    )
    data.Sort(_, direction) -> {
      let position = case direction {
        data.Ascending -> rank
        data.Descending -> count(index) - 1 - rank
      }
      #(position % index.size, position / index.size)
    }
  }
  let assert [#(source, title), ..] = list.drop(index.matches, slot)
  let serial = round * list.length(titles) + source + 1
  let district = case round % 4 {
    0 -> "North"
    1 -> "East"
    2 -> "South"
    _ -> "West"
  }
  Record(
    "SR-" <> string.pad_start(int.to_string(serial), 6, "0"),
    title,
    round + 1,
    district,
  )
}
