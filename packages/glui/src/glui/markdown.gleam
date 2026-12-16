//// CommonMark document parsing and decoding. HTML is literal and images never fetch data.

import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/result
import glui/effect
import glui/json

pub type Document {
  Document(List(Element))
}

pub type Element {
  Text(String)
  Strong(List(Element))
  Emphasis(List(Element))
  Strike(List(Element))
  Code(String)
  Link(String, List(Element))
  Image(List(Element))
  Task(Bool)
  Break
  Paragraph(List(Element))
  Heading(Int, List(Element))
  Quote(List(Element))
  Fence(String, List(Element))
  Items(Option(Int), List(Element))
  Item(List(Element))
  Table(List(Element))
  Row(Bool, List(Element))
  Cell(List(Element))
  Rule
  Group(List(Element))
}

pub type DecodeError {
  MalformedJson(String)
  InvalidDocument
  InvalidHeading
  InvalidList
  InvalidElement
}

pub type ParseError {
  Host(effect.Error)
  Decode(DecodeError)
}

pub fn parse(
  source: String,
  then: fn(Result(Document, ParseError)) -> msg,
) -> effect.Effect(msg) {
  effect.markdown(source, fn(response) {
    then(case response {
      Ok(raw) -> decode(raw) |> result.map_error(Decode)
      Error(error) -> Error(Host(error))
    })
  })
}

pub fn decode(raw: String) -> Result(Document, DecodeError) {
  case json.parse(raw) {
    Ok(json.Array(nodes)) ->
      list.try_map(nodes, decode_element) |> result.map(Document)
    Ok(_) -> Error(InvalidDocument)
    Error(reason) -> Error(MalformedJson(reason))
  }
}

fn decode_element(value: json.Value) -> Result(Element, DecodeError) {
  case value {
    json.Array([json.String(kind), json.String(text), json.Array(nodes)]) -> {
      use children <- result.try(list.try_map(nodes, decode_element))
      case kind {
        "text" -> Ok(Text(text))
        "code" -> Ok(Code(text))
        "strong" -> Ok(Strong(children))
        "emphasis" -> Ok(Emphasis(children))
        "strike" -> Ok(Strike(children))
        "link" -> Ok(Link(text, children))
        "image" -> Ok(Image(children))
        "task" -> Ok(Task(text == "checked"))
        "break" -> Ok(Break)
        "paragraph" -> Ok(Paragraph(children))
        "heading" ->
          case int.parse(text) {
            Ok(level) if level >= 1 && level <= 6 -> Ok(Heading(level, children))
            _ -> Error(InvalidHeading)
          }
        "quote" -> Ok(Quote(children))
        "literal" | "fence" -> Ok(Fence(text, children))
        "ul" -> Ok(Items(None, children))
        "ol" ->
          case int.parse(text) {
            Ok(first) -> Ok(Items(Some(first), children))
            _ -> Error(InvalidList)
          }
        "item" -> Ok(Item(children))
        "table" -> Ok(Table(children))
        "table_head" | "table_row" -> Ok(Row(kind == "table_head", children))
        "cell" -> Ok(Cell(children))
        "rule" -> Ok(Rule)
        "group" -> Ok(Group(children))
        _ -> Error(InvalidElement)
      }
    }
    _ -> Error(InvalidElement)
  }
}
