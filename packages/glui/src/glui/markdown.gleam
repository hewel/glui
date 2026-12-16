//// Selectable CommonMark documents. HTML is literal and images never fetch data.

import gleam/bit_array
import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/result
import gleam/string
import glui
import glui/components as c
import glui/effect
import glui/i18n
import glui/json
import glui/style as s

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

pub type Options(msg) {
  Options(
    translator: i18n.Translator,
    selectable: Bool,
    on_link: Option(fn(String) -> msg),
  )
}

pub fn options(t: i18n.Translator) -> Options(msg) {
  Options(t, True, None)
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

pub fn view(t: i18n.Translator, document: Document) -> glui.Node(msg) {
  view_with(document, options(t))
}

pub fn view_with(document: Document, options: Options(msg)) -> glui.Node(msg) {
  let Document(elements) = document
  c.column(content(elements, options, [], [])) |> glui.style([s.min_w(0)])
}

// Tight lists can mix bare inline runs and nested blocks without a paragraph.
fn content(elements, opts, pending, nodes) {
  case elements {
    [] -> list.reverse(flush(pending, opts, nodes))
    [first, ..rest] ->
      case first {
        Text(_)
        | Code(_)
        | Strong(_)
        | Emphasis(_)
        | Strike(_)
        | Link(_, _)
        | Image(_)
        | Task(_)
        | Break -> content(rest, opts, [first, ..pending], nodes)
        _ ->
          content(rest, opts, [], [
            block(first, opts),
            ..flush(pending, opts, nodes)
          ])
      }
  }
}

fn flush(pending, opts, nodes) {
  case pending {
    [] -> nodes
    _ -> [inline(list.reverse(pending), opts, []), ..nodes]
  }
}

fn block(element: Element, opts: Options(msg)) -> glui.Node(msg) {
  case element {
    Heading(level, children) -> {
      let size = case level {
        1 -> 29
        2 -> 23
        3 -> 19
        _ -> 16
      }
      inline(children, opts, [s.text_px(size), s.bold(), s.line_height(125)])
      |> glui.role("heading")
      |> glui.attr("a11y_level", int.to_string(level))
      |> glui.label(plain(children))
      |> glui.style([s.margin_sides(4, 0, 0, 0)])
    }
    Paragraph(children) | Cell(children) -> inline(children, opts, [])
    Rule -> c.divider() |> glui.style([s.margin_y(1)])
    Quote(children) ->
      c.panel(content(children, opts, [], []))
      |> glui.label(
        i18n.text_or(opts.translator, "glui-markdown.quote", "Block quote", []),
      )
      |> glui.style([s.p(3), s.gap(2)])
    Fence(language, children) -> {
      let source =
        c.text(string.remove_suffix(plain(children), "\n"))
        |> glui.attr("font", "monospace")
        |> glui.selectable(opts.selectable)
        |> glui.style([s.text_px(14), s.text_wrap(), s.line_height(145)])
      c.panel(case language {
        "" -> [source]
        _ -> [c.badge(language, c.Neutral), source]
      })
      |> glui.label(
        i18n.text_or(
          opts.translator,
          "glui-markdown.code",
          "Code or plain text",
          [],
        ),
      )
      |> glui.style([s.p(3), s.gap(2)])
    }
    Items(first, items) ->
      c.column(
        list.index_map(items, fn(item, index) {
          let marker = case first {
            None -> "•"
            Some(n) -> int.to_string(n + index) <> "."
          }
          c.row([
            c.text(marker) |> glui.style([s.text_token("muted"), s.weight(600)]),
            block(item, opts) |> glui.style([s.grow(), s.min_w(0), s.gap(2)]),
          ])
          |> glui.style([s.gap(2), s.items_start()])
        }),
      )
      |> glui.style([s.gap(1), s.px(2)])
    Item(children) | Group(children) ->
      c.column(content(children, opts, [], []))
    Table(rows) ->
      c.column(list.map(rows, block(_, opts)))
      |> glui.label(
        i18n.text_or(opts.translator, "glui-markdown.table", "Table", []),
      )
      |> glui.style([s.gap(1), s.clip(), s.rounded_px(8)])
    Row(header, cells) ->
      c.row(
        list.map(cells, fn(cell) {
          let node = case cell, header {
            Cell(children), True -> inline(children, opts, [s.weight(600)])
            _, _ -> block(cell, opts)
          }
          glui.style(node, [s.grow(), s.basis_px(0), s.min_w(0), s.p(2)])
        }),
      )
      |> glui.style([
        s.w_percent(100),
        s.items_start(),
        s.gap(0),
        s.bg_token(case header {
          True -> "selection"
          False -> "subtle"
        }),
      ])
    _ -> inline([element], opts, [])
  }
}

fn plain(elements) {
  string.concat(
    list.map(elements, fn(element) {
      case element {
        Text(value) | Code(value) -> value
        Break -> "\n"
        Strong(children)
        | Emphasis(children)
        | Strike(children)
        | Link(_, children)
        | Image(children) -> plain(children)
        _ -> ""
      }
    }),
  )
}

// A run's parts are accumulated backwards, then joined once, even for many
// adjacent equally styled fragments. A destination also delimits a click target.
type Run {
  Run(parts: List(String), styles: List(glui.Inline), url: String)
}

fn add(acc, text, styles, url) {
  case acc {
    [Run(parts, previous, target), ..rest]
      if previous == styles && target == url
    -> [Run([text, ..parts], styles, url), ..rest]
    _ -> [Run([text], styles, url), ..acc]
  }
}

fn with_style(styles, style) {
  case list.contains(styles, style) {
    True -> styles
    False -> [style, ..styles]
  }
}

fn runs(elements, opts: Options(msg), styles, url, acc) {
  list.fold(elements, acc, fn(acc, element) {
    case element {
      Text(text) -> add(acc, text, styles, url)
      Break -> add(acc, "\n", styles, url)
      Task(checked) ->
        add(
          acc,
          case checked {
            True -> "☑ "
            False -> "☐ "
          },
          styles,
          url,
        )
      Code(text) -> add(acc, text, [glui.Code, ..styles], url)
      Strong(children) ->
        runs(children, opts, with_style(styles, glui.Bold), url, acc)
      Emphasis(children) ->
        runs(children, opts, with_style(styles, glui.Italic), url, acc)
      Strike(children) ->
        runs(children, opts, with_style(styles, glui.Strikethrough), url, acc)
      Link(target, children) -> {
        let target = case opts.on_link {
          Some(_) -> safe_url(target)
          None -> ""
        }
        let linked =
          styles
          |> with_style(glui.Token("accent"))
          |> with_style(glui.Underline)
        runs(children, opts, linked, target, acc)
      }
      Image(children) ->
        add(
          acc,
          i18n.text_or(
            opts.translator,
            "glui-markdown.image",
            "[Image: {title}]",
            [#("title", i18n.Text(plain(children)))],
          ),
          styles,
          url,
        )
      _ -> acc
    }
  })
}

// Also guard links supplied through a manually assembled document or JSON.
fn safe_url(url) {
  case url {
    "http://" <> rest
      | "https://" <> rest
      | "mailto:" <> rest
      | "#" <> rest
      if rest != ""
    ->
      case string.code_unit_size(url) <= 2048 && clean_url(<<rest:utf8>>) {
        True -> url
        False -> ""
      }
    _ -> ""
  }
}

fn clean_url(bytes) {
  case bytes {
    <<byte, rest:bytes>> if byte > 32 && byte != 127 -> clean_url(rest)
    <<>> -> True
    _ -> False
  }
}

fn inline(elements, opts, styles) {
  let runs = runs(elements, opts, [], "", []) |> list.reverse
  let chunks =
    list.fold(runs, Chunk([], 0, 0, "", []), fn(chunk, run) {
      let text = case run.parts {
        [text] -> text
        parts -> string.concat(list.reverse(parts))
      }
      let span = glui.Span(text, run.styles)
      add_run(chunk, span, run.url)
    })
  let nodes =
    finish(chunks)
    |> list.reverse
    |> list.map(fn(pair) {
      let #(spans, target) = pair
      let node = case target, opts.on_link {
        "", _ | _, None ->
          glui.rich_text(spans) |> glui.selectable(opts.selectable)
        _, Some(open) -> {
          let label = spans |> list.map(fn(span) { span.text }) |> string.concat
          c.link("", label, open(target))
        }
      }
      node
      |> glui.style([
        s.text_wrap(),
        s.line_height(150),
        s.shrink(),
        s.min_w(0),
        s.max_w_percent(100),
        ..styles
      ])
    })
  c.row(nodes)
  |> glui.style([s.gap(0), s.baseline(), s.wrap(), s.min_w(0), s.w_percent(100)])
}

const max_bytes = 49_152

// The six Markdown styles together cost 18 bytes plus ';' and five digits.
// Even 200 fully styled spans therefore need at most 4802 metadata bytes.
type Chunk {
  Chunk(
    spans: List(glui.Span),
    count: Int,
    bytes: Int,
    url: String,
    done: List(#(List(glui.Span), String)),
  )
}

fn finish(chunk: Chunk) {
  case chunk.spans {
    [] -> chunk.done
    _ -> [#(list.reverse(chunk.spans), chunk.url), ..chunk.done]
  }
}

fn append_span(chunk: Chunk, span: glui.Span, url) {
  let size = string.code_unit_size(span.text)
  case
    chunk.count == 200 || chunk.bytes + size > max_bytes || url != chunk.url
  {
    True -> Chunk([span], 1, size, url, finish(chunk))
    False ->
      Chunk(
        [span, ..chunk.spans],
        chunk.count + 1,
        chunk.bytes + size,
        url,
        chunk.done,
      )
  }
}

// Size slices by average grapheme width, then check their actual byte counts.
// Native grapheme slicing avoids revalidating large ASCII buffers byte by byte.
fn add_run(chunk, span: glui.Span, url) {
  let bytes = string.code_unit_size(span.text)
  case bytes <= max_bytes {
    True -> append_span(chunk, span, url)
    False -> {
      let count = string.length(span.text)
      case count {
        1 ->
          split_span(
            chunk,
            bit_array.from_string(span.text),
            0,
            max_bytes,
            span,
            url,
          )
        _ -> {
          let pieces = { bytes + max_bytes - 1 } / max_bytes
          let size = { count + pieces - 1 } / pieces
          slice_run(chunk, span, url, 0, size, count)
        }
      }
    }
  }
}

fn slice_run(chunk, span: glui.Span, url, offset, size, count) {
  let part = glui.Span(string.slice(span.text, offset, size), span.styles)
  let next = add_run(chunk, part, url)
  case offset + size >= count {
    True -> next
    False -> slice_run(next, span, url, offset + size, size, count)
  }
}

// A UTF-8 boundary is at most three bytes back, even for an arbitrarily
// long combining sequence. Never expand the entire input to a character list.
fn split_span(chunk, bits, offset, size, span: glui.Span, url) {
  let end = offset + size
  case bits {
    <<_:bytes-size(end), byte, _:bytes>> if byte >= 128 && byte < 192 ->
      split_span(chunk, bits, offset, size - 1, span, url)
    _ -> {
      let assert Ok(part) = bit_array.slice(bits, offset, size)
      let assert Ok(text) = bit_array.to_string(part)
      let next = append_span(chunk, glui.Span(text, span.styles), url)
      let offset = offset + size
      let remaining = bit_array.byte_size(bits) - offset
      case remaining {
        0 -> next
        _ ->
          split_span(
            next,
            bits,
            offset,
            int.min(remaining, max_bytes),
            span,
            url,
          )
      }
    }
  }
}
