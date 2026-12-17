import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import lustre/attribute.{attribute, class, href, id, rel, target}
import lustre/element.{type Element}
import lustre/element/html

pub type TocItem {
  TocItem(level: Int, id: String, text: String)
}

pub type ParsedDoc(msg) {
  ParsedDoc(title: String, toc: List(TocItem), body: List(Element(msg)))
}

type ParseCtx {
  ParseCtx(docs_prefix: String, repo_url: String)
}

type ParseState(msg) {
  ParseState(
    title: Option(String),
    toc: List(TocItem),
    used_ids: List(String),
    blocks: List(Element(msg)),
  )
}

pub fn parse(
  source: String,
  docs_prefix: String,
  repo_url: String,
) -> ParsedDoc(msg) {
  let ctx = ParseCtx(docs_prefix: docs_prefix, repo_url: repo_url)
  let lines =
    source
    |> string.replace("\r\n", "\n")
    |> string.split("\n")

  let initial = ParseState(title: None, toc: [], used_ids: [], blocks: [])
  let final_state = parse_blocks(lines, ctx, initial)

  ParsedDoc(
    title: option.unwrap(final_state.title, "Documentation"),
    toc: list.reverse(final_state.toc),
    body: list.reverse(final_state.blocks),
  )
}

fn parse_blocks(
  lines: List(String),
  ctx: ParseCtx,
  state: ParseState(msg),
) -> ParseState(msg) {
  case lines {
    [] -> state
    [line, ..rest] -> {
      let trimmed = string.trim(line)
      case trimmed {
        "" -> parse_blocks(rest, ctx, state)
        _ -> {
          case is_fence_start(trimmed) {
            Some(lang) -> {
              let #(code_lines, remaining) = take_until_fence(rest, [])
              let block = render_code_block(lang, string.join(code_lines, "\n"))
              parse_blocks(
                remaining,
                ctx,
                ParseState(..state, blocks: [block, ..state.blocks]),
              )
            }
            None ->
              case parse_heading(trimmed) {
                Some(#(level, raw_text)) -> {
                  let plain = strip_inline_syntax(raw_text)
                  case level == 1 && option.is_none(state.title) {
                    True ->
                      parse_blocks(
                        rest,
                        ctx,
                        ParseState(..state, title: Some(plain)),
                      )
                    False -> {
                      let #(slug, used_ids) =
                        unique_slug(slugify(plain), state.used_ids)
                      let inline_nodes = parse_inline(raw_text, ctx)
                      let heading_el = render_heading(level, slug, inline_nodes)
                      let next_toc = case level == 2 || level == 3 {
                        True -> [
                          TocItem(level: level, id: slug, text: plain),
                          ..state.toc
                        ]
                        False -> state.toc
                      }
                      parse_blocks(
                        rest,
                        ctx,
                        ParseState(
                          ..state,
                          toc: next_toc,
                          used_ids: used_ids,
                          blocks: [heading_el, ..state.blocks],
                        ),
                      )
                    }
                  }
                }
                None ->
                  case is_horizontal_rule(trimmed) {
                    True ->
                      parse_blocks(
                        rest,
                        ctx,
                        ParseState(
                          ..state,
                          blocks: [html.hr([class("docs-hr")]), ..state.blocks],
                        ),
                      )
                    False ->
                      case string.starts_with(trimmed, ">") {
                        True -> {
                          let #(quote_lines, remaining) =
                            take_blockquote([line, ..rest], [])
                          let inner =
                            parse_blocks(
                              quote_lines,
                              ctx,
                              ParseState(
                                title: Some(""),
                                toc: [],
                                used_ids: state.used_ids,
                                blocks: [],
                              ),
                            )
                          let quote_el =
                            html.blockquote(
                              [class("docs-quote")],
                              list.reverse(inner.blocks),
                            )
                          parse_blocks(
                            remaining,
                            ctx,
                            ParseState(
                              ..state,
                              blocks: [quote_el, ..state.blocks],
                            ),
                          )
                        }
                        False ->
                          case is_table_start(line, rest) {
                            True -> {
                              let #(header_line, body_lines, remaining) =
                                take_table(line, rest)
                              let table_el =
                                render_table(header_line, body_lines, ctx)
                              parse_blocks(
                                remaining,
                                ctx,
                                ParseState(
                                  ..state,
                                  blocks: [table_el, ..state.blocks],
                                ),
                              )
                            }
                            False ->
                              case detect_list_marker(line) {
                                Some(#(indent, ordered, _)) -> {
                                  let #(list_el, remaining) =
                                    parse_list([line, ..rest], indent, ordered, ctx)
                                  parse_blocks(
                                    remaining,
                                    ctx,
                                    ParseState(
                                      ..state,
                                      blocks: [list_el, ..state.blocks],
                                    ),
                                  )
                                }
                                None -> {
                                  let #(para_lines, remaining) =
                                    take_paragraph([line, ..rest], [])
                                  let text =
                                    para_lines
                                    |> list.map(string.trim)
                                    |> string.join(" ")
                                  let p_el =
                                    html.p([], parse_inline(text, ctx))
                                  parse_blocks(
                                    remaining,
                                    ctx,
                                    ParseState(
                                      ..state,
                                      blocks: [p_el, ..state.blocks],
                                    ),
                                  )
                                }
                              }
                          }
                      }
                  }
              }
          }
        }
      }
    }
  }
}

// ---------------------------------------------------------------------------
// Headings & slugs
// ---------------------------------------------------------------------------

fn parse_heading(trimmed: String) -> Option(#(Int, String)) {
  case string.starts_with(trimmed, "#### ") {
    True -> Some(#(4, string.trim(string.drop_start(trimmed, 5))))
    False ->
      case string.starts_with(trimmed, "### ") {
        True -> Some(#(3, string.trim(string.drop_start(trimmed, 4))))
        False ->
          case string.starts_with(trimmed, "## ") {
            True -> Some(#(2, string.trim(string.drop_start(trimmed, 3))))
            False ->
              case string.starts_with(trimmed, "# ") {
                True -> Some(#(1, string.trim(string.drop_start(trimmed, 2))))
                False -> None
              }
          }
      }
  }
}

fn render_heading(
  level: Int,
  slug: String,
  children: List(Element(msg)),
) -> Element(msg) {
  let anchor =
    html.a(
      [
        href("#" <> slug),
        class("docs-heading-anchor"),
        attribute("aria-label", "Link to section"),
      ],
      [html.text("#")],
    )
  let content = list.append(children, [anchor])
  case level {
    2 -> html.h2([id(slug), class("docs-h2")], content)
    3 -> html.h3([id(slug), class("docs-h3")], content)
    4 -> html.h4([id(slug), class("docs-h4")], content)
    _ -> html.h2([id(slug), class("docs-h2")], content)
  }
}

pub fn slugify(text: String) -> String {
  let raw =
    text
    |> string.lowercase
    |> string.to_graphemes
    |> list.fold(#([], False), fn(acc, g) {
      let #(chars, prev_dash) = acc
      case is_slug_alnum(g) {
        True -> #([g, ..chars], False)
        False ->
          case g == " " || g == "-" || g == "_" || g == "/" {
            True ->
              case prev_dash || list.is_empty(chars) {
                True -> #(chars, prev_dash)
                False -> #(["-", ..chars], True)
              }
            False -> #(chars, prev_dash)
          }
      }
    })

  let built =
    raw.0
    |> list.reverse
    |> string.join("")
    |> trim_trailing_dashes

  case built {
    "" -> "section"
    s -> s
  }
}

fn trim_trailing_dashes(s: String) -> String {
  case string.ends_with(s, "-") {
    True -> trim_trailing_dashes(string.drop_end(s, 1))
    False -> s
  }
}

fn is_slug_alnum(g: String) -> Bool {
  string.contains("abcdefghijklmnopqrstuvwxyz0123456789", g)
}

fn unique_slug(base: String, used: List(String)) -> #(String, List(String)) {
  case list.contains(used, base) {
    False -> #(base, [base, ..used])
    True -> find_unique_slug(base, 2, used)
  }
}

fn find_unique_slug(
  base: String,
  n: Int,
  used: List(String),
) -> #(String, List(String)) {
  let candidate = base <> "-" <> int.to_string(n)
  case list.contains(used, candidate) {
    False -> #(candidate, [candidate, ..used])
    True -> find_unique_slug(base, n + 1, used)
  }
}

// ---------------------------------------------------------------------------
// Fenced code blocks
// ---------------------------------------------------------------------------

fn is_fence_start(trimmed: String) -> Option(String) {
  case string.starts_with(trimmed, "```") {
    True -> Some(string.trim(string.drop_start(trimmed, 3)))
    False -> None
  }
}

fn take_until_fence(
  lines: List(String),
  acc: List(String),
) -> #(List(String), List(String)) {
  case lines {
    [] -> #(list.reverse(acc), [])
    [line, ..rest] ->
      case string.starts_with(string.trim(line), "```") {
        True -> #(list.reverse(acc), rest)
        False -> take_until_fence(rest, [line, ..acc])
      }
  }
}

fn render_code_block(lang: String, code: String) -> Element(msg) {
  let display_lang = case lang {
    "" -> "text"
    other -> other
  }
  let code_lines = string.split(code, "\n")
  let highlighted =
    code_lines
    |> list.index_map(fn(line, idx) {
      let line_el = highlight_code_line(lang, line)
      case idx == 0 {
        True -> line_el
        False -> [html.text("\n"), ..line_el]
      }
    })
    |> list.flatten

  html.div([class("docs-code-card")], [
    html.div([class("docs-code-header")], [
      html.span([class("docs-code-lang")], [html.text(display_lang)]),
      html.button(
        [
          attribute("type", "button"),
          class("docs-code-copy"),
          attribute("data-copy-code", code),
          attribute("aria-label", "Copy code"),
        ],
        [html.text("Copy")],
      ),
    ]),
    html.pre([class("docs-code-pre")], [
      html.code([class("font-mono")], highlighted),
    ]),
  ])
}

fn highlight_code_line(lang: String, line: String) -> List(Element(msg)) {
  let trimmed = string.trim_start(line)
  case lang {
    "sh" | "bash" | "shell" | "toml" | "ftl" | "powershell" ->
      case string.starts_with(trimmed, "#") {
        True -> [html.span([class("syn-muted")], [html.text(line)])]
        False -> highlight_shell_or_toml(lang, line)
      }
    "gleam" | "rust" ->
      case string.starts_with(trimmed, "//") {
        True -> [html.span([class("syn-muted")], [html.text(line)])]
        False -> highlight_gleam_or_rust(lang, line)
      }
    _ -> [html.text(line)]
  }
}

fn highlight_shell_or_toml(lang: String, line: String) -> List(Element(msg)) {
  let trimmed = string.trim_start(line)
  case lang == "toml" && string.starts_with(trimmed, "[") {
    True -> [html.span([class("syn-ty")], [html.text(line)])]
    False ->
      case string.split_once(line, " # ") {
        Ok(#(before, comment)) -> [
          html.text(before),
          html.span([class("syn-muted")], [html.text(" # " <> comment)]),
        ]
        Error(_) -> [html.text(line)]
      }
  }
}

fn highlight_gleam_or_rust(lang: String, line: String) -> List(Element(msg)) {
  // Split inline trailing comment only if outside quotes
  let #(code_part, comment_part) = split_inline_slash_comment(line)
  let tokens = tokenize_code(code_part, lang)
  case comment_part {
    "" -> tokens
    c -> list.append(tokens, [html.span([class("syn-muted")], [html.text(c)])])
  }
}

fn split_inline_slash_comment(line: String) -> #(String, String) {
  split_comment_loop(string.to_graphemes(line), False, [])
}

fn split_comment_loop(
  chars: List(String),
  in_str: Bool,
  acc: List(String),
) -> #(String, String) {
  case chars {
    [] -> #(string.join(list.reverse(acc), ""), "")
    ["\\", c, ..rest] if in_str ->
      split_comment_loop(rest, in_str, [c, "\\", ..acc])
    ["\"", ..rest] -> split_comment_loop(rest, !in_str, ["\"", ..acc])
    ["/", "/", ..rest] if !in_str -> #(
      string.join(list.reverse(acc), ""),
      "//" <> string.join(rest, ""),
    )
    [c, ..rest] -> split_comment_loop(rest, in_str, [c, ..acc])
  }
}

fn tokenize_code(code: String, lang: String) -> List(Element(msg)) {
  tokenize_loop(string.to_graphemes(code), lang, [])
  |> list.reverse
}

fn tokenize_loop(
  chars: List(String),
  lang: String,
  acc: List(Element(msg)),
) -> List(Element(msg)) {
  case chars {
    [] -> acc
    ["\"", ..rest] -> {
      let #(str_chars, remaining) = take_string_literal(rest, ["\""])
      let text = string.join(list.reverse(str_chars), "")
      tokenize_loop(
        remaining,
        lang,
        [html.span([class("syn-str")], [html.text(text)]), ..acc],
      )
    }
    [c, ..rest] ->
      case is_ident_start(c) {
        True -> {
          let #(word_chars, remaining) = take_ident(rest, [c])
          let word = string.join(list.reverse(word_chars), "")
          let node = classify_word(word, lang)
          tokenize_loop(remaining, lang, [node, ..acc])
        }
        False ->
          case is_digit(c) {
            True -> {
              let #(num_chars, remaining) = take_digits(rest, [c])
              let num = string.join(list.reverse(num_chars), "")
              tokenize_loop(
                remaining,
                lang,
                [html.span([class("syn-num")], [html.text(num)]), ..acc],
              )
            }
            False -> {
              let #(plain_chars, remaining) = take_plain_code(rest, [c])
              let plain = string.join(list.reverse(plain_chars), "")
              tokenize_loop(remaining, lang, [html.text(plain), ..acc])
            }
          }
      }
  }
}

fn take_string_literal(
  chars: List(String),
  acc: List(String),
) -> #(List(String), List(String)) {
  case chars {
    [] -> #(acc, [])
    ["\\", c, ..rest] -> take_string_literal(rest, [c, "\\", ..acc])
    ["\"", ..rest] -> #(["\"", ..acc], rest)
    [c, ..rest] -> take_string_literal(rest, [c, ..acc])
  }
}

fn take_ident(
  chars: List(String),
  acc: List(String),
) -> #(List(String), List(String)) {
  case chars {
    [c, ..rest] ->
      case is_ident_char(c) {
        True -> take_ident(rest, [c, ..acc])
        False -> #(acc, [c, ..rest])
      }
    [] -> #(acc, [])
  }
}

fn take_digits(
  chars: List(String),
  acc: List(String),
) -> #(List(String), List(String)) {
  case chars {
    [c, ..rest] ->
      case is_digit(c) || c == "." || c == "_" {
        True -> take_digits(rest, [c, ..acc])
        False -> #(acc, [c, ..rest])
      }
    [] -> #(acc, [])
  }
}

fn take_plain_code(
  chars: List(String),
  acc: List(String),
) -> #(List(String), List(String)) {
  case chars {
    [] -> #(acc, [])
    [c, ..rest] ->
      case c == "\"" || is_ident_start(c) || is_digit(c) {
        True -> #(acc, [c, ..rest])
        False -> take_plain_code(rest, [c, ..acc])
      }
  }
}

fn is_ident_start(c: String) -> Bool {
  string.contains(
    "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ_",
    c,
  )
}

fn is_ident_char(c: String) -> Bool {
  is_ident_start(c) || is_digit(c)
}

fn is_digit(c: String) -> Bool {
  string.contains("0123456789", c)
}

fn classify_word(word: String, lang: String) -> Element(msg) {
  let is_kw = case lang {
    "rust" ->
      list.contains(
        [
          "pub", "fn", "struct", "enum", "impl", "trait", "let", "mut",
          "match", "if", "else", "use", "const", "return", "for", "in",
          "where", "type", "mod", "async", "await",
        ],
        word,
      )
    _ ->
      list.contains(
        [
          "pub", "fn", "type", "import", "let", "case", "const", "use", "as",
          "if", "else", "opaque", "assert", "todo", "panic",
        ],
        word,
      )
  }
  case is_kw {
    True -> html.span([class("syn-kw")], [html.text(word)])
    False ->
      case is_uppercase_start(word) {
        True -> html.span([class("syn-ty")], [html.text(word)])
        False -> html.text(word)
      }
  }
}

fn is_uppercase_start(word: String) -> Bool {
  case string.first(word) {
    Ok(c) -> string.contains("ABCDEFGHIJKLMNOPQRSTUVWXYZ", c)
    Error(_) -> False
  }
}

// ---------------------------------------------------------------------------
// Tables (supporting escaped \| inside cells)
// ---------------------------------------------------------------------------

fn is_table_start(line: String, rest: List(String)) -> Bool {
  case string.contains(line, "|"), rest {
    True, [sep, ..] -> is_table_separator(sep)
    _, _ -> False
  }
}

fn is_table_separator(line: String) -> Bool {
  let trimmed = string.trim(line)
  case string.contains(trimmed, "-") && string.contains(trimmed, "|") {
    False -> False
    True ->
      trimmed
      |> string.to_graphemes
      |> list.all(fn(g) { g == "|" || g == "-" || g == ":" || g == " " })
  }
}

fn take_table(
  header_line: String,
  rest: List(String),
) -> #(String, List(String), List(String)) {
  let after_sep = case rest {
    [_sep, ..rows] -> rows
    [] -> []
  }
  let #(body_rows, remaining) = take_table_rows(after_sep, [])
  #(header_line, body_rows, remaining)
}

fn take_table_rows(
  lines: List(String),
  acc: List(String),
) -> #(List(String), List(String)) {
  case lines {
    [] -> #(list.reverse(acc), [])
    [line, ..rest] -> {
      let trimmed = string.trim(line)
      case trimmed != "" && string.contains(trimmed, "|") {
        True -> take_table_rows(rest, [line, ..acc])
        False -> #(list.reverse(acc), [line, ..rest])
      }
    }
  }
}

fn split_table_cells(line: String) -> List(String) {
  let trimmed = string.trim(line)
  let without_leading = case string.starts_with(trimmed, "|") {
    True -> string.drop_start(trimmed, 1)
    False -> trimmed
  }
  let without_outer = case string.ends_with(without_leading, "|") && !string.ends_with(without_leading, "\\|") {
    True -> string.drop_end(without_leading, 1)
    False -> without_leading
  }
  split_unescaped_pipes(string.to_graphemes(without_outer), [], [])
  |> list.map(string.trim)
}

fn split_unescaped_pipes(
  chars: List(String),
  current: List(String),
  cells: List(String),
) -> List(String) {
  case chars {
    [] -> {
      let cell = string.join(list.reverse(current), "")
      list.reverse([cell, ..cells])
    }
    ["\\", "|", ..rest] ->
      split_unescaped_pipes(rest, ["|", ..current], cells)
    ["|", ..rest] -> {
      let cell = string.join(list.reverse(current), "")
      split_unescaped_pipes(rest, [], [cell, ..cells])
    }
    [c, ..rest] -> split_unescaped_pipes(rest, [c, ..current], cells)
  }
}

fn render_table(
  header_line: String,
  body_lines: List(String),
  ctx: ParseCtx,
) -> Element(msg) {
  let headers = split_table_cells(header_line)
  html.div([class("docs-table-wrap")], [
    html.table([class("docs-table")], [
      html.thead([], [
        html.tr(
          [],
          list.map(headers, fn(cell) {
            html.th([], parse_inline(cell, ctx))
          }),
        ),
      ]),
      html.tbody(
        [],
        list.map(body_lines, fn(row_line) {
          let cells = split_table_cells(row_line)
          html.tr(
            [],
            list.map(cells, fn(cell) {
              html.td([], parse_inline(cell, ctx))
            }),
          )
        }),
      ),
    ]),
  ])
}

// ---------------------------------------------------------------------------
// Blockquotes & horizontal rules
// ---------------------------------------------------------------------------

fn is_horizontal_rule(trimmed: String) -> Bool {
  trimmed == "---" || trimmed == "***" || trimmed == "___"
}

fn take_blockquote(
  lines: List(String),
  acc: List(String),
) -> #(List(String), List(String)) {
  case lines {
    [] -> #(list.reverse(acc), [])
    [line, ..rest] -> {
      let trimmed = string.trim_start(line)
      case string.starts_with(trimmed, ">") {
        True -> {
          let inner = string.drop_start(trimmed, 1)
          let cleaned = case string.starts_with(inner, " ") {
            True -> string.drop_start(inner, 1)
            False -> inner
          }
          take_blockquote(rest, [cleaned, ..acc])
        }
        False -> #(list.reverse(acc), [line, ..rest])
      }
    }
  }
}

// ---------------------------------------------------------------------------
// Lists (indentation-aware, mixed nested ul/ol)
// ---------------------------------------------------------------------------

fn count_leading_spaces(line: String) -> Int {
  count_spaces_loop(string.to_graphemes(line), 0)
}

fn count_spaces_loop(chars: List(String), n: Int) -> Int {
  case chars {
    [" ", ..rest] -> count_spaces_loop(rest, n + 1)
    ["\t", ..rest] -> count_spaces_loop(rest, n + 2)
    _ -> n
  }
}

fn detect_list_marker(line: String) -> Option(#(Int, Bool, String)) {
  let indent = count_leading_spaces(line)
  let trimmed = string.trim_start(line)
  case string.starts_with(trimmed, "- ") || string.starts_with(trimmed, "* ") {
    True -> Some(#(indent, False, string.drop_start(trimmed, 2)))
    False ->
      case strip_ordered_marker(trimmed) {
        Some(content) -> Some(#(indent, True, content))
        None -> None
      }
  }
}

fn strip_ordered_marker(trimmed: String) -> Option(String) {
  strip_ordered_loop(string.to_graphemes(trimmed), False)
}

fn strip_ordered_loop(chars: List(String), seen_digit: Bool) -> Option(String) {
  case chars {
    [c, ..rest] ->
      case is_digit(c) {
        True -> strip_ordered_loop(rest, True)
        False ->
          case c == "." && seen_digit {
            True ->
              case rest {
                [" ", ..content] -> Some(string.join(content, ""))
                _ -> None
              }
            False -> None
          }
      }
    [] -> None
  }
}

fn parse_list(
  lines: List(String),
  base_indent: Int,
  ordered: Bool,
  ctx: ParseCtx,
) -> #(Element(msg), List(String)) {
  let #(items, remaining) =
    parse_list_items(lines, base_indent, ordered, ctx, [])
  let el = case ordered {
    True -> html.ol([class("docs-ol")], items)
    False -> html.ul([class("docs-ul")], items)
  }
  #(el, remaining)
}

fn parse_list_items(
  lines: List(String),
  base_indent: Int,
  ordered: Bool,
  ctx: ParseCtx,
  acc: List(Element(msg)),
) -> #(List(Element(msg)), List(String)) {
  case lines {
    [] -> #(list.reverse(acc), [])
    [line, ..rest] -> {
      case string.trim(line) == "" {
        True ->
          // Look ahead: if next non-blank line continues this same list at base_indent, keep going
          case rest {
            [next, ..] ->
              case detect_list_marker(next) {
                Some(#(ni, no, _)) if ni == base_indent && no == ordered ->
                  parse_list_items(rest, base_indent, ordered, ctx, acc)
                _ -> #(list.reverse(acc), rest)
              }
            [] -> #(list.reverse(acc), [])
          }
        False ->
          case detect_list_marker(line) {
            Some(#(indent, item_ordered, content))
              if indent == base_indent && item_ordered == ordered
            -> {
              let #(text_parts, sub_els, remaining) =
                collect_list_item_body(rest, base_indent, ctx, [content], [])
              let item_text = string.join(list.reverse(text_parts), " ")
              let item_children =
                list.append(
                  parse_inline(item_text, ctx),
                  list.reverse(sub_els),
                )
              let li = html.li([], item_children)
              parse_list_items(
                remaining,
                base_indent,
                ordered,
                ctx,
                [li, ..acc],
              )
            }
            _ -> #(list.reverse(acc), [line, ..rest])
          }
      }
    }
  }
}

fn collect_list_item_body(
  lines: List(String),
  parent_indent: Int,
  ctx: ParseCtx,
  text_acc: List(String),
  sub_acc: List(Element(msg)),
) -> #(List(String), List(Element(msg)), List(String)) {
  case lines {
    [] -> #(text_acc, sub_acc, [])
    [line, ..rest] -> {
      let trimmed = string.trim(line)
      case trimmed == "" {
        True -> #(text_acc, sub_acc, [line, ..rest])
        False ->
          case detect_list_marker(line) {
            Some(#(indent, sub_ordered, _)) if indent > parent_indent -> {
              let #(sub_list, after_sub) =
                parse_list([line, ..rest], indent, sub_ordered, ctx)
              collect_list_item_body(
                after_sub,
                parent_indent,
                ctx,
                text_acc,
                [sub_list, ..sub_acc],
              )
            }
            Some(_) -> #(text_acc, sub_acc, [line, ..rest])
            None -> {
              let indent = count_leading_spaces(line)
              case
                indent > parent_indent
                && !is_fence_line(trimmed)
                && option.is_none(parse_heading(trimmed))
              {
                True ->
                  collect_list_item_body(
                    rest,
                    parent_indent,
                    ctx,
                    [trimmed, ..text_acc],
                    sub_acc,
                  )
                False -> #(text_acc, sub_acc, [line, ..rest])
              }
            }
          }
      }
    }
  }
}

fn is_fence_line(trimmed: String) -> Bool {
  string.starts_with(trimmed, "```")
}

// ---------------------------------------------------------------------------
// Paragraphs
// ---------------------------------------------------------------------------

fn take_paragraph(
  lines: List(String),
  acc: List(String),
) -> #(List(String), List(String)) {
  case lines {
    [] -> #(list.reverse(acc), [])
    [line, ..rest] -> {
      let trimmed = string.trim(line)
      let stops_para =
        trimmed == ""
        || is_fence_line(trimmed)
        || option.is_some(parse_heading(trimmed))
        || is_horizontal_rule(trimmed)
        || string.starts_with(trimmed, ">")
        || option.is_some(detect_list_marker(line))
        || is_table_start(line, rest)

      case stops_para && !list.is_empty(acc) {
        True -> #(list.reverse(acc), [line, ..rest])
        False -> take_paragraph(rest, [line, ..acc])
      }
    }
  }
}

// ---------------------------------------------------------------------------
// Inline parsing (`code`, **bold**, *italic*, [label](href), escapes)
// ---------------------------------------------------------------------------

fn parse_inline(text: String, ctx: ParseCtx) -> List(Element(msg)) {
  parse_inline_chars(string.to_graphemes(text), ctx, [], [])
}

fn flush_text(buf: List(String), acc: List(Element(msg))) -> List(Element(msg)) {
  case buf {
    [] -> acc
    _ -> [html.text(string.join(list.reverse(buf), "")), ..acc]
  }
}

fn parse_inline_chars(
  chars: List(String),
  ctx: ParseCtx,
  buf: List(String),
  acc: List(Element(msg)),
) -> List(Element(msg)) {
  case chars {
    [] -> list.reverse(flush_text(buf, acc))

    // Backslash escape for markdown punctuation
    ["\\", c, ..rest] ->
      case string.contains("\\`*_{}[]()#+-.!|", c) {
        True -> parse_inline_chars(rest, ctx, [c, ..buf], acc)
        False -> parse_inline_chars(rest, ctx, [c, "\\", ..buf], acc)
      }

    // Inline code span
    ["`", ..rest] ->
      case take_until_char(rest, "`", []) {
        Some(#(code_text, after)) -> {
          let next_acc = [
            html.code([class("docs-inline-code")], [html.text(code_text)]),
            ..flush_text(buf, acc)
          ]
          parse_inline_chars(after, ctx, [], next_acc)
        }
        None -> parse_inline_chars(rest, ctx, ["`", ..buf], acc)
      }

    // Link [label](href)
    ["[", ..rest] ->
      case parse_link(rest) {
        Some(#(label_raw, href_raw, after)) -> {
          let link_el = render_link(label_raw, href_raw, ctx)
          let next_acc = [link_el, ..flush_text(buf, acc)]
          parse_inline_chars(after, ctx, [], next_acc)
        }
        None -> parse_inline_chars(rest, ctx, ["[", ..buf], acc)
      }

    // Bold **...**
    ["*", "*", ..rest] ->
      case take_until_double_star(rest, []) {
        Some(#(bold_raw, after)) -> {
          let next_acc = [
            html.strong([], parse_inline(bold_raw, ctx)),
            ..flush_text(buf, acc)
          ]
          parse_inline_chars(after, ctx, [], next_acc)
        }
        None -> parse_inline_chars(rest, ctx, ["*", "*", ..buf], acc)
      }

    // Italic *...* (must not immediately start with space)
    ["*", next_c, ..rest] if next_c != " " && next_c != "*" ->
      case take_until_single_star([next_c, ..rest], []) {
        Some(#(em_raw, after)) -> {
          let next_acc = [
            html.em([], parse_inline(em_raw, ctx)),
            ..flush_text(buf, acc)
          ]
          parse_inline_chars(after, ctx, [], next_acc)
        }
        None -> parse_inline_chars([next_c, ..rest], ctx, ["*", ..buf], acc)
      }

    [c, ..rest] -> parse_inline_chars(rest, ctx, [c, ..buf], acc)
  }
}

fn take_until_char(
  chars: List(String),
  target: String,
  acc: List(String),
) -> Option(#(String, List(String))) {
  case chars {
    [] -> None
    [c, ..rest] if c == target -> Some(#(string.join(list.reverse(acc), ""), rest))
    [c, ..rest] -> take_until_char(rest, target, [c, ..acc])
  }
}

fn take_until_double_star(
  chars: List(String),
  acc: List(String),
) -> Option(#(String, List(String))) {
  case chars {
    [] -> None
    ["*", "*", ..rest] ->
      case acc {
        [] -> None
        _ -> Some(#(string.join(list.reverse(acc), ""), rest))
      }
    [c, ..rest] -> take_until_double_star(rest, [c, ..acc])
  }
}

fn take_until_single_star(
  chars: List(String),
  acc: List(String),
) -> Option(#(String, List(String))) {
  case chars {
    [] -> None
    ["*", ..rest] ->
      case acc {
        [] -> None
        [" ", ..] -> None
        _ -> Some(#(string.join(list.reverse(acc), ""), rest))
      }
    [c, ..rest] -> take_until_single_star(rest, [c, ..acc])
  }
}

fn parse_link(
  chars: List(String),
) -> Option(#(String, String, List(String))) {
  case take_link_label(chars, False, []) {
    Some(#(label, ["(", ..after_open])) ->
      case take_until_char(after_open, ")", []) {
        Some(#(url, after_close)) -> Some(#(label, string.trim(url), after_close))
        None -> None
      }
    _ -> None
  }
}

fn take_link_label(
  chars: List(String),
  in_code: Bool,
  acc: List(String),
) -> Option(#(String, List(String))) {
  case chars {
    [] -> None
    ["`", ..rest] -> take_link_label(rest, !in_code, ["`", ..acc])
    ["]", ..rest] if !in_code ->
      Some(#(string.join(list.reverse(acc), ""), rest))
    [c, ..rest] -> take_link_label(rest, in_code, [c, ..acc])
  }
}

fn render_link(
  label_raw: String,
  href_raw: String,
  ctx: ParseCtx,
) -> Element(msg) {
  let #(resolved, is_external) = rewrite_href(href_raw, ctx)
  let children = parse_inline(label_raw, ctx)
  case is_external {
    True ->
      html.a(
        [
          href(resolved),
          target("_blank"),
          rel("noopener noreferrer"),
          class("docs-link docs-link-ext"),
        ],
        children,
      )
    False -> html.a([href(resolved), class("docs-link")], children)
  }
}

fn rewrite_href(raw: String, ctx: ParseCtx) -> #(String, Bool) {
  case string.starts_with(raw, "https://") || string.starts_with(raw, "http://") {
    True -> #(raw, True)
    False ->
      case string.starts_with(raw, "#") {
        True -> #(raw, False)
        False ->
          case string.starts_with(raw, "../") {
            True -> {
              let repo_path = string.drop_start(raw, 3)
              let kind = case string.ends_with(repo_path, "/") {
                True -> "/tree/main/"
                False -> "/blob/main/"
              }
              #(ctx.repo_url <> kind <> repo_path, True)
            }
            False -> {
              // Relative doc link like reactivity.md or testing-and-debugging.md#machine-readable-streams
              let #(path_part, fragment_part) = case string.split_once(raw, "#") {
                Ok(#(p, f)) -> #(p, "#" <> f)
                Error(_) -> #(raw, "")
              }
              case string.ends_with(path_part, ".md") {
                True -> {
                  let cleaned =
                    path_part
                    |> strip_prefix("./")
                    |> strip_prefix("docs/")
                    |> string.drop_end(3)
                  #(ctx.docs_prefix <> "/" <> cleaned <> "/" <> fragment_part, False)
                }
                False -> #(raw, False)
              }
            }
          }
      }
  }
}

fn strip_prefix(s: String, prefix: String) -> String {
  case string.starts_with(s, prefix) {
    True -> string.drop_start(s, string.length(prefix))
    False -> s
  }
}

fn strip_inline_syntax(raw: String) -> String {
  raw
  |> string.replace("`", "")
  |> string.replace("**", "")
}
