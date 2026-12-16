import gleam/list
import gleam/string

pub type Segment {
  Literal(String)
  Variable(String)
}

pub fn compile(source: String) -> Result(List(Segment), String) {
  scan(source, [])
}

fn scan(source, acc) {
  let #(raw, next) = case string.split_once(source, "{") {
    Error(_) -> #(source, Error(Nil))
    Ok(#(raw, rest)) -> #(raw, Ok(rest))
  }
  let acc = case raw {
    "" -> acc
    _ -> [Literal(string.replace(raw, "}}", "}")), ..acc]
  }
  case string.contains(string.replace(raw, "}}", ""), "}"), next {
    True, _ -> Error("unmatched }")
    False, Error(_) -> Ok(list.reverse(acc))
    False, Ok("{" <> rest) -> scan(rest, [Literal("{"), ..acc])
    False, Ok(rest) ->
      case string.split_once(rest, "}") {
        Error(_) -> Error("unclosed {")
        Ok(#(name, tail)) ->
          case string.trim(name) == "" || string.contains(name, "{") {
            True -> Error("invalid placeholder")
            False -> scan(tail, [Variable(name), ..acc])
          }
      }
  }
}
