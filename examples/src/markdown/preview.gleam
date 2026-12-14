//// Typed view of the bounded, inert CommonMark projection from the host.

import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/result
import gleam/string
import glui/style as s
import glui
import glui/components as c
import glui/json

/// Validated parse tree received from the local Markdown parser.
pub opaque type Document {
  Document(List(Element))
}

type Element {
  Element(kind: String, text: String, children: List(Element))
}

type Run {
  Run(text: String, styles: List(s.Style), mono: Bool)
  Break
}

/// Decode all preview nodes or reject an invalid host response.
pub fn decode(source: String) -> Result(Document, Nil) {
  case json.parse(source) {
    Ok(json.Array(elements)) ->
      list.try_map(elements, decode_element) |> result.map(Document)
    _ -> Error(Nil)
  }
}

fn decode_element(value: json.Value) -> Result(Element, Nil) {
  case value {
    json.Array([json.String(kind), json.String(text), json.Array(children)]) -> {
      use children <- result.try(list.try_map(children, decode_element))
      Ok(Element(kind, text, children))
    }
    _ -> Error(Nil)
  }
}

/// Renders Markdown structure without rendering HTML or loading external assets.
pub fn view(document: Document) -> List(glui.Node(msg)) {
  let Document(elements) = document
  case elements {
    [] -> [
      c.text("文档为空。在左侧输入 Markdown 开始。") |> glui.style([s.text_token("muted")]),
    ]
    _ -> content(elements, [], [])
  }
}

fn content(
  remaining: List(Element),
  pending: List(Element),
  rendered: List(glui.Node(msg)),
) -> List(glui.Node(msg)) {
  case remaining {
    [] -> list.reverse(flush_inline(pending, rendered))
    [first, ..rest] ->
      case first.kind {
        "text"
        | "code"
        | "break"
        | "task"
        | "strong"
        | "emphasis"
        | "strike"
        | "link"
        | "image" -> content(rest, [first, ..pending], rendered)
        _ ->
          content(rest, [], [block(first), ..flush_inline(pending, rendered)])
      }
  }
}

fn flush_inline(
  pending: List(Element),
  rendered: List(glui.Node(msg)),
) -> List(glui.Node(msg)) {
  case pending {
    [] -> rendered
    _ -> [inline(list.reverse(pending), []), ..rendered]
  }
}

fn block(element: Element) -> glui.Node(msg) {
  case element.kind {
    "heading" -> {
      let size = case element.text {
        "1" -> 29
        "2" -> 23
        "3" -> 19
        _ -> 16
      }
      inline(element.children, [s.text_px(size), s.bold(), s.line_height(125)])
      |> glui.role("heading")
      |> glui.label(plain(element.children))
      |> glui.style([s.margin_sides(4, 0, 0, 0)])
    }
    "paragraph" -> inline(element.children, [])
    "rule" -> c.divider() |> glui.style([s.margin_y(1)])
    "quote" ->
      c.panel(content(element.children, [], []))
      |> glui.label("引用")
      |> glui.style([s.p(3), s.gap(2)])
    "fence" | "literal" -> code_block(element)
    "ul" -> list_block(element.children, None)
    "ol" -> {
      let first = case int.parse(element.text) {
        Ok(number) -> number
        Error(_) -> 1
      }
      list_block(element.children, Some(first))
    }
    "table" -> table(element.children)
    _ -> c.column(content(element.children, [], []))
  }
}

fn code_block(element: Element) -> glui.Node(msg) {
  let text = plain(element.children) |> string.remove_suffix("\n")
  let source =
    c.text(text)
    |> glui.attr("font", "monospace")
    |> glui.style([s.text_px(14), s.text_wrap(), s.line_height(145)])
  let children = case element.text {
    "" -> [source]
    language -> [c.badge(language, c.Neutral), source]
  }
  c.panel(children) |> glui.label("代码或纯文本") |> glui.style([s.p(3), s.gap(2)])
}

fn list_block(items: List(Element), first: Option(Int)) -> glui.Node(msg) {
  c.column(
    list.index_map(items, fn(item, index) {
      let marker = case first {
        None -> "•"
        Some(first) -> int.to_string(first + index) <> "."
      }
      c.row([
        c.text(marker) |> glui.style([s.text_token("muted"), s.weight(600)]),
        c.column(content(item.children, [], []))
          |> glui.style([s.grow(), s.min_w(0), s.gap(2)]),
      ])
      |> glui.style([s.gap(2), s.items_start()])
    }),
  )
  |> glui.style([s.gap(1), s.px(2)])
}

fn table(rows: List(Element)) -> glui.Node(msg) {
  c.column(
    list.map(rows, fn(row) {
      let header = row.kind == "table_head"
      c.row(
        list.map(row.children, fn(cell) {
          inline(cell.children, case header {
            True -> [s.weight(600)]
            False -> []
          })
          |> glui.style([s.grow(), s.basis_px(0), s.min_w(0), s.p(2)])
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
    }),
  )
  |> glui.label("表格")
  |> glui.style([s.gap(1), s.clip(), s.rounded_px(8)])
}

fn inline(elements: List(Element), styles: List(s.Style)) -> glui.Node(msg) {
  let runs = list.reverse(to_runs(elements, styles, []))
  c.column(lines(runs, [], []))
  |> glui.style([s.gap(0), s.min_w(0), s.w_percent(100)])
}

fn to_runs(
  elements: List(Element),
  styles: List(s.Style),
  acc: List(Run),
) -> List(Run) {
  list.fold(elements, acc, fn(acc, element) {
    case element.kind {
      "text" -> [Run(element.text, styles, False), ..acc]
      "break" -> [Break, ..acc]
      "code" -> [
        Run(
          element.text,
          [
            s.bg_token("subtle"),
            s.px(1),
            s.rounded_px(3),
            s.text_token("accent"),
            ..styles
          ],
          True,
        ),
        ..acc
      ]
      "task" -> [
        Run(
          case element.text {
            "checked" -> "☑ "
            _ -> "☐ "
          },
          styles,
          False,
        ),
        ..acc
      ]
      "strong" -> to_runs(element.children, [s.bold(), ..styles], acc)
      "emphasis" -> to_runs(element.children, [s.weight(600), ..styles], acc)
      "strike" -> [
        Run(
          "~~" <> plain(element.children) <> "~~",
          [s.text_token("muted"), ..styles],
          False,
        ),
        ..acc
      ]
      "link" ->
        to_runs(element.children, [s.text_token("accent"), ..styles], acc)
      "image" -> [
        Run(
          "[图片：" <> plain(element.children) <> "]",
          [s.text_token("muted"), ..styles],
          False,
        ),
        ..acc
      ]
      _ -> to_runs(element.children, styles, acc)
    }
  })
}

fn lines(
  remaining: List(Run),
  row: List(glui.Node(msg)),
  rows: List(glui.Node(msg)),
) -> List(glui.Node(msg)) {
  case remaining {
    [] -> list.reverse([line(row), ..rows])
    [Break, ..rest] -> lines(rest, [], [line(row), ..rows])
    [Run(text, styles, mono), ..rest] -> {
      let text =
        c.text(text)
        |> glui.style([
          s.text_wrap(),
          s.line_height(150),
          s.shrink(),
          s.min_w(0),
          s.max_w_percent(100),
          ..styles
        ])
      let text = case mono {
        True -> glui.attr(text, "font", "monospace")
        False -> text
      }
      lines(rest, [text, ..row], rows)
    }
  }
}

fn line(row: List(glui.Node(msg))) -> glui.Node(msg) {
  c.row(list.reverse(row))
  |> glui.style([s.gap(0), s.baseline(), s.wrap(), s.w_percent(100)])
}

fn plain(elements: List(Element)) -> String {
  string.concat(
    list.map(elements, fn(element) {
      case element.kind, element.children {
        "break", _ -> "\n"
        _, [] -> element.text
        _, children -> plain(children)
      }
    }),
  )
}
