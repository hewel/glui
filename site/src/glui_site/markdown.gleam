import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import lustre/attribute.{attribute, class, href, id, rel, target}
import lustre/element.{type Element}
import lustre/element/html
import lustre/event

pub type TocItem {
  TocItem(level: Int, id: String, text: String)
}

pub type SearchSection {
  SearchSection(heading_id: String, heading: String, text: String)
}

pub type DocAst {
  DocAst(
    title: String,
    toc: List(TocItem),
    blocks: List(Block),
    sections: List(SearchSection),
  )
}

pub type Block {
  HeadingBlock(level: Int, slug: String, inlines: List(Inline))
  ParagraphBlock(inlines: List(Inline))
  CodeBlock(index: Int, lang: String, code: String)
  QuoteBlock(blocks: List(Block))
  TableBlock(headers: List(List(Inline)), rows: List(List(List(Inline))))
  ListBlock(ordered: Bool, items: List(ListItem))
  RuleBlock
}

pub type ListItem {
  ListItem(inlines: List(Inline), children: List(Block))
}

pub type Inline {
  TextInline(String)
  CodeInline(String)
  StrongInline(List(Inline))
  EmInline(List(Inline))
  LinkInline(children: List(Inline), raw_href: String)
}

pub type RenderConfig(msg) {
  RenderConfig(
    slug: String,
    docs_prefix: String,
    repo_url: String,
    copied_id: Option(String),
    copy_label: String,
    copied_label: String,
    on_copy_code: fn(String, String) -> msg,
    on_copy_anchor: fn(String) -> msg,
    copy_icon: fn(Bool) -> Element(msg),
  )
}

type ParseState {
  ParseState(
    title: Option(String),
    toc: List(TocItem),
    used_ids: List(String),
    code_count: Int,
    blocks: List(Block),
    current_heading_id: String,
    current_heading_text: String,
    current_section_texts: List(String),
    sections: List(SearchSection),
  )
}

pub fn parse_ast(source: String) -> DocAst {
  let lines =
    source
    |> string.replace("\r\n", "\n")
    |> string.split("\n")

  let initial =
    ParseState(
      title: None,
      toc: [],
      used_ids: [],
      code_count: 0,
      blocks: [],
      current_heading_id: "",
      current_heading_text: "",
      current_section_texts: [],
      sections: [],
    )

  let final_state =
    parse_blocks(lines, initial)
    |> flush_section

  DocAst(
    title: option.unwrap(final_state.title, "Documentation"),
    toc: list.reverse(final_state.toc),
    blocks: list.reverse(final_state.blocks),
    sections: list.reverse(final_state.sections),
  )
}

fn flush_section(state: ParseState) -> ParseState {
  let body =
    state.current_section_texts
    |> list.reverse
    |> string.join(" ")
    |> string.trim

  case state.current_heading_text == "" && body == "" {
    True -> state
    False -> {
      let sec =
        SearchSection(
          heading_id: state.current_heading_id,
          heading: state.current_heading_text,
          text: body,
        )
      ParseState(
        ..state,
        current_section_texts: [],
        sections: [sec, ..state.sections],
      )
    }
  }
}

fn push_section_text(state: ParseState, txt: String) -> ParseState {
  let cleaned = string.trim(txt)
  case cleaned {
    "" -> state
    _ ->
      ParseState(
        ..state,
        current_section_texts: [cleaned, ..state.current_section_texts],
      )
  }
}

fn parse_blocks(lines: List(String), state: ParseState) -> ParseState {
  case lines {
    [] -> state
    [line, ..rest] -> {
      let trimmed = string.trim(line)
      case trimmed {
        "" -> parse_blocks(rest, state)
        _ ->
          case is_fence_start(trimmed) {
            Some(lang) -> {
              let #(code_lines, remaining) = take_until_fence(rest, [])
              let code = string.join(code_lines, "\n")
              let block = CodeBlock(index: state.code_count, lang: lang, code: code)
              parse_blocks(
                remaining,
                ParseState(
                  ..state,
                  code_count: state.code_count + 1,
                  blocks: [block, ..state.blocks],
                ),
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
                        ParseState(
                          ..state,
                          title: Some(plain),
                          current_heading_text: plain,
                        ),
                      )
                    False -> {
                      let flushed = flush_section(state)
                      let #(slug, used_ids) =
                        unique_slug(slugify(plain), flushed.used_ids)
                      let inlines = parse_inline(raw_text)
                      let block =
                        HeadingBlock(level: level, slug: slug, inlines: inlines)
                      let next_toc = case level == 2 || level == 3 {
                        True -> [
                          TocItem(level: level, id: slug, text: plain),
                          ..flushed.toc
                        ]
                        False -> flushed.toc
                      }
                      parse_blocks(
                        rest,
                        ParseState(
                          ..flushed,
                          toc: next_toc,
                          used_ids: used_ids,
                          blocks: [block, ..flushed.blocks],
                          current_heading_id: slug,
                          current_heading_text: plain,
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
                        ParseState(..state, blocks: [RuleBlock, ..state.blocks]),
                      )
                    False ->
                      case string.starts_with(trimmed, ">") {
                        True -> {
                          let #(quote_lines, remaining) =
                            take_blockquote([line, ..rest], [])
                          let inner =
                            parse_blocks(
                              quote_lines,
                              ParseState(
                                title: Some(""),
                                toc: [],
                                used_ids: state.used_ids,
                                code_count: state.code_count,
                                blocks: [],
                                current_heading_id: "",
                                current_heading_text: "",
                                current_section_texts: [],
                                sections: [],
                              ),
                            )
                          let plain_quote =
                            quote_lines
                            |> list.map(strip_inline_syntax)
                            |> string.join(" ")
                          let next_state =
                            ParseState(
                              ..state,
                              code_count: inner.code_count,
                              blocks: [
                                QuoteBlock(list.reverse(inner.blocks)),
                                ..state.blocks
                              ],
                            )
                            |> push_section_text(plain_quote)
                          parse_blocks(remaining, next_state)
                        }
                        False ->
                          case is_table_start(line, rest) {
                            True -> {
                              let #(header_line, body_lines, remaining) =
                                take_table(line, rest)
                              let headers =
                                split_table_cells(header_line)
                                |> list.map(parse_inline)
                              let rows =
                                list.map(body_lines, fn(row_line) {
                                  split_table_cells(row_line)
                                  |> list.map(parse_inline)
                                })
                              let plain_cells =
                                [header_line, ..body_lines]
                                |> list.flat_map(split_table_cells)
                                |> list.map(strip_inline_syntax)
                                |> string.join(" ")
                              let next_state =
                                ParseState(
                                  ..state,
                                  blocks: [
                                    TableBlock(headers: headers, rows: rows),
                                    ..state.blocks
                                  ],
                                )
                                |> push_section_text(plain_cells)
                              parse_blocks(remaining, next_state)
                            }
                            False ->
                              case detect_list_marker(line) {
                                Some(#(indent, ordered, _)) -> {
                                  let #(list_block, plain_text, remaining) =
                                    parse_list([line, ..rest], indent, ordered)
                                  let next_state =
                                    ParseState(
                                      ..state,
                                      blocks: [list_block, ..state.blocks],
                                    )
                                    |> push_section_text(plain_text)
                                  parse_blocks(remaining, next_state)
                                }
                                None -> {
                                  let #(para_lines, remaining) =
                                    take_paragraph([line, ..rest], [])
                                  let text =
                                    para_lines
                                    |> list.map(string.trim)
                                    |> string.join(" ")
                                  let inlines = parse_inline(text)
                                  let next_state =
                                    ParseState(
                                      ..state,
                                      blocks: [
                                        ParagraphBlock(inlines),
                                        ..state.blocks
                                      ],
                                    )
                                    |> push_section_text(strip_inline_syntax(text))
                                  parse_blocks(remaining, next_state)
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
// AST Rendering to Lustre Elements
// ---------------------------------------------------------------------------

pub fn render_ast(ast: DocAst, cfg: RenderConfig(msg)) -> List(Element(msg)) {
  list.map(ast.blocks, fn(block) { render_block(block, cfg) })
}

fn render_block(block: Block, cfg: RenderConfig(msg)) -> Element(msg) {
  case block {
    HeadingBlock(level, slug, inlines) -> {
      let anchor_id = "anchor-" <> cfg.slug <> "-" <> slug
      let is_copied = cfg.copied_id == Some(anchor_id)
      let anchor_btn =
        html.button(
          [
            attribute("type", "button"),
            class(case is_copied {
              True -> "docs-heading-anchor docs-heading-anchor-copied"
              False -> "docs-heading-anchor"
            }),
            attribute("aria-label", "Copy link to section"),
            event.on_click(cfg.on_copy_anchor(slug)),
          ],
          [
            html.text(case is_copied {
              True -> cfg.copied_label
              False -> "#"
            }),
          ],
        )
      let children = list.append(render_inlines(inlines, cfg), [anchor_btn])
      case level {
        2 -> html.h2([id(slug), class("docs-h2")], children)
        3 -> html.h3([id(slug), class("docs-h3")], children)
        4 -> html.h4([id(slug), class("docs-h4")], children)
        _ -> html.h2([id(slug), class("docs-h2")], children)
      }
    }

    ParagraphBlock(inlines) -> html.p([], render_inlines(inlines, cfg))

    CodeBlock(index, lang, code) -> render_code_block(index, lang, code, cfg)

    QuoteBlock(inner) ->
      html.blockquote(
        [class("docs-quote")],
        list.map(inner, fn(b) { render_block(b, cfg) }),
      )

    TableBlock(headers, rows) ->
      html.div([class("docs-table-wrap")], [
        html.table([class("docs-table")], [
          html.thead([], [
            html.tr(
              [],
              list.map(headers, fn(cell) {
                html.th([], render_inlines(cell, cfg))
              }),
            ),
          ]),
          html.tbody(
            [],
            list.map(rows, fn(row) {
              html.tr(
                [],
                list.map(row, fn(cell) {
                  html.td([], render_inlines(cell, cfg))
                }),
              )
            }),
          ),
        ]),
      ])

    ListBlock(ordered, items) -> {
      let rendered_items =
        list.map(items, fn(item) {
          let head_nodes = render_inlines(item.inlines, cfg)
          let child_nodes =
            list.map(item.children, fn(b) { render_block(b, cfg) })
          html.li([], list.append(head_nodes, child_nodes))
        })
      case ordered {
        True -> html.ol([class("docs-ol")], rendered_items)
        False -> html.ul([class("docs-ul")], rendered_items)
      }
    }

    RuleBlock -> html.hr([class("docs-hr")])
  }
}

fn render_inlines(
  inlines: List(Inline),
  cfg: RenderConfig(msg),
) -> List(Element(msg)) {
  list.map(inlines, fn(inl) {
    case inl {
      TextInline(t) -> html.text(t)
      CodeInline(c) ->
        html.code([class("docs-inline-code")], [html.text(c)])
      StrongInline(children) ->
        html.strong([], render_inlines(children, cfg))
      EmInline(children) -> html.em([], render_inlines(children, cfg))
      LinkInline(children, raw_href) -> {
        let #(resolved, is_external) = rewrite_href(raw_href, cfg)
        let inner = render_inlines(children, cfg)
        case is_external {
          True ->
            html.a(
              [
                href(resolved),
                target("_blank"),
                rel("noopener noreferrer"),
                class("docs-link docs-link-ext"),
              ],
              inner,
            )
          False -> html.a([href(resolved), class("docs-link")], inner)
        }
      }
    }
  })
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
// Fenced code blocks & Upgraded Multi-Language Syntax Highlighting
// ---------------------------------------------------------------------------

fn is_fence_start(trimmed: String) -> Option(String) {
  case string.starts_with(trimmed, "```") {
    True -> Some(string.lowercase(string.trim(string.drop_start(trimmed, 3))))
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

fn render_code_block(
  index: Int,
  lang: String,
  code: String,
  cfg: RenderConfig(msg),
) -> Element(msg) {
  let display_lang = case lang {
    "" -> "text"
    other -> other
  }
  let code_id = "doc-code-" <> cfg.slug <> "-" <> int.to_string(index)
  let is_copied = cfg.copied_id == Some(code_id)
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
          attribute(
            "data-copied",
            case is_copied {
              True -> "true"
              False -> "false"
            },
          ),
          event.on_click(cfg.on_copy_code(code_id, code)),
        ],
        [
          cfg.copy_icon(is_copied),
          html.span([], [
            html.text(case is_copied {
              True -> cfg.copied_label
              False -> cfg.copy_label
            }),
          ]),
        ],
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
    "gleam" | "rust" | "rs" ->
      case string.starts_with(trimmed, "//") {
        True -> [html.span([class("syn-muted")], [html.text(line)])]
        False -> highlight_gleam_or_rust(lang, line)
      }
    "sh" | "bash" | "shell" | "zsh" | "powershell" | "ps1" ->
      case string.starts_with(trimmed, "#") {
        True -> [html.span([class("syn-muted")], [html.text(line)])]
        False -> highlight_shell_line(line)
      }
    "toml" ->
      case string.starts_with(trimmed, "#") {
        True -> [html.span([class("syn-muted")], [html.text(line)])]
        False -> highlight_toml_line(line)
      }
    "json" | "ndjson" -> highlight_json_line(line)
    "ftl" ->
      case string.starts_with(trimmed, "#") {
        True -> [html.span([class("syn-muted")], [html.text(line)])]
        False -> highlight_ftl_line(line)
      }
    _ -> [html.text(line)]
  }
}

// --- Shell / Bash ---

fn highlight_shell_line(line: String) -> List(Element(msg)) {
  let #(code_part, comment_part) = split_inline_hash_comment(line)
  let tokens =
    tokenize_shell(string.to_graphemes(code_part), True, [])
    |> list.reverse
  case comment_part {
    "" -> tokens
    c -> list.append(tokens, [html.span([class("syn-muted")], [html.text(c)])])
  }
}

fn split_inline_hash_comment(line: String) -> #(String, String) {
  split_hash_loop(string.to_graphemes(line), "", [])
}

fn split_hash_loop(
  chars: List(String),
  quote: String,
  acc: List(String),
) -> #(String, String) {
  case chars {
    [] -> #(string.join(list.reverse(acc), ""), "")
    ["\\", c, ..rest] if quote == "\"" ->
      split_hash_loop(rest, quote, [c, "\\", ..acc])
    ["\"", ..rest] if quote == "" ->
      split_hash_loop(rest, "\"", ["\"", ..acc])
    ["'", ..rest] if quote == "" ->
      split_hash_loop(rest, "'", ["'", ..acc])
    [c, ..rest] if quote != "" && c == quote ->
      split_hash_loop(rest, "", [c, ..acc])
    [" ", "#", ..rest] if quote == "" -> #(
      string.join(list.reverse(acc), ""),
      " #" <> string.join(rest, ""),
    )
    [c, ..rest] -> split_hash_loop(rest, quote, [c, ..acc])
  }
}

fn tokenize_shell(
  chars: List(String),
  expect_cmd: Bool,
  acc: List(Element(msg)),
) -> List(Element(msg)) {
  case chars {
    [] -> acc
    [" ", ..rest] -> {
      let #(ws, remaining) = take_spaces(rest, [" "])
      tokenize_shell(
        remaining,
        expect_cmd,
        [html.text(string.join(list.reverse(ws), "")), ..acc],
      )
    }
    ["\"", ..rest] -> {
      let #(str_chars, remaining) = take_string_literal(rest, ["\""])
      let text = string.join(list.reverse(str_chars), "")
      tokenize_shell(
        remaining,
        False,
        [html.span([class("syn-str")], [html.text(text)]), ..acc],
      )
    }
    ["'", ..rest] -> {
      let #(str_chars, remaining) = take_single_quote_literal(rest, ["'"])
      let text = string.join(list.reverse(str_chars), "")
      tokenize_shell(
        remaining,
        False,
        [html.span([class("syn-str")], [html.text(text)]), ..acc],
      )
    }
    ["|", ..rest] ->
      tokenize_shell(
        rest,
        True,
        [html.span([class("syn-kw")], [html.text("|")]), ..acc],
      )
    ["&", "&", ..rest] ->
      tokenize_shell(
        rest,
        True,
        [html.span([class("syn-kw")], [html.text("&&")]), ..acc],
      )
    _ -> {
      let #(word_chars, remaining) = take_shell_word(chars, [])
      let word = string.join(list.reverse(word_chars), "")
      case word {
        "$" ->
          tokenize_shell(
            remaining,
            True,
            [html.span([class("syn-kw")], [html.text("$")]), ..acc],
          )
        _ -> {
          let #(node, next_expect) = classify_shell_word(word, expect_cmd)
          tokenize_shell(remaining, next_expect, [node, ..acc])
        }
      }
    }
  }
}

fn classify_shell_word(word: String, expect_cmd: Bool) -> #(Element(msg), Bool) {
  case string.starts_with(word, "-") {
    True -> #(html.span([class("syn-ty")], [html.text(word)]), False)
    False ->
      case string.split_once(word, "=") {
        Ok(#(lhs, rhs)) ->
          case expect_cmd && lhs != "" && !string.contains(lhs, "/") {
            True -> #(
              html.span([], [
                html.span([class("syn-kw")], [html.text(lhs)]),
                html.text("="),
                html.span([class("syn-str")], [html.text(rhs)]),
              ]),
              True,
            )
            False -> classify_shell_plain(word, expect_cmd)
          }
        Error(_) -> classify_shell_plain(word, expect_cmd)
      }
  }
}

fn classify_shell_plain(word: String, expect_cmd: Bool) -> #(Element(msg), Bool) {
  case expect_cmd {
    True -> #(html.span([class("syn-fn")], [html.text(word)]), False)
    False ->
      case string.starts_with(word, "$") {
        True -> #(html.span([class("syn-num")], [html.text(word)]), False)
        False -> #(html.text(word), False)
      }
  }
}

fn take_spaces(
  chars: List(String),
  acc: List(String),
) -> #(List(String), List(String)) {
  case chars {
    [" ", ..rest] -> take_spaces(rest, [" ", ..acc])
    _ -> #(acc, chars)
  }
}

fn take_shell_word(
  chars: List(String),
  acc: List(String),
) -> #(List(String), List(String)) {
  case chars {
    [] -> #(acc, [])
    [c, ..rest] ->
      case c == " " || c == "\"" || c == "'" || c == "|" {
        True -> #(acc, [c, ..rest])
        False -> take_shell_word(rest, [c, ..acc])
      }
  }
}

fn take_single_quote_literal(
  chars: List(String),
  acc: List(String),
) -> #(List(String), List(String)) {
  case chars {
    [] -> #(acc, [])
    ["'", ..rest] -> #(["'", ..acc], rest)
    [c, ..rest] -> take_single_quote_literal(rest, [c, ..acc])
  }
}

// --- TOML ---

fn highlight_toml_line(line: String) -> List(Element(msg)) {
  let trimmed = string.trim_start(line)
  case string.starts_with(trimmed, "[") {
    True -> [html.span([class("syn-ty")], [html.text(line)])]
    False -> {
      let #(code_part, comment_part) = split_inline_hash_comment(line)
      let nodes = case string.split_once(code_part, "=") {
        Ok(#(key, val)) -> [
          html.span([class("syn-fn")], [html.text(key)]),
          html.text("="),
          ..tokenize_json_or_toml_value(val)
        ]
        Error(_) -> tokenize_json_or_toml_value(code_part)
      }
      case comment_part {
        "" -> nodes
        c -> list.append(nodes, [html.span([class("syn-muted")], [html.text(c)])])
      }
    }
  }
}

// --- JSON / NDJSON ---

fn highlight_json_line(line: String) -> List(Element(msg)) {
  tokenize_json_loop(string.to_graphemes(line), [])
  |> list.reverse
}

fn tokenize_json_loop(
  chars: List(String),
  acc: List(Element(msg)),
) -> List(Element(msg)) {
  case chars {
    [] -> acc
    ["\"", ..rest] -> {
      let #(str_chars, remaining) = take_string_literal(rest, ["\""])
      let text = string.join(list.reverse(str_chars), "")
      let is_key = starts_with_colon(remaining)
      let cls = case is_key {
        True -> "syn-fn"
        False -> "syn-str"
      }
      tokenize_json_loop(
        remaining,
        [html.span([class(cls)], [html.text(text)]), ..acc],
      )
    }
    [c, ..rest] ->
      case is_ident_start(c) {
        True -> {
          let #(word_chars, remaining) = take_ident(rest, [c])
          let word = string.join(list.reverse(word_chars), "")
          let node = case word == "true" || word == "false" || word == "null" {
            True -> html.span([class("syn-num")], [html.text(word)])
            False -> html.text(word)
          }
          tokenize_json_loop(remaining, [node, ..acc])
        }
        False ->
          case is_digit(c) {
            True -> {
              let #(num_chars, remaining) = take_digits(rest, [c])
              let num = string.join(list.reverse(num_chars), "")
              tokenize_json_loop(
                remaining,
                [html.span([class("syn-num")], [html.text(num)]), ..acc],
              )
            }
            False -> {
              let #(plain_chars, remaining) = take_plain_code(rest, [c])
              let plain = string.join(list.reverse(plain_chars), "")
              tokenize_json_loop(remaining, [html.text(plain), ..acc])
            }
          }
      }
  }
}

fn starts_with_colon(chars: List(String)) -> Bool {
  case chars {
    [" ", ..rest] -> starts_with_colon(rest)
    [":", ..] -> True
    _ -> False
  }
}

fn tokenize_json_or_toml_value(val: String) -> List(Element(msg)) {
  tokenize_json_loop(string.to_graphemes(val), [])
  |> list.reverse
}

// --- Fluent (.ftl) ---

fn highlight_ftl_line(line: String) -> List(Element(msg)) {
  let indented = string.starts_with(line, " ") || string.starts_with(line, "\t")
  case !indented, string.split_once(line, "=") {
    True, Ok(#(lhs, rhs)) -> [
      html.span([class("syn-fn")], [html.text(lhs)]),
      html.text("="),
      ..highlight_ftl_expr(rhs)
    ]
    _, _ -> highlight_ftl_expr(line)
  }
}

fn highlight_ftl_expr(text: String) -> List(Element(msg)) {
  highlight_ftl_loop(string.to_graphemes(text), [], [])
  |> list.reverse
}

fn highlight_ftl_loop(
  chars: List(String),
  buf: List(String),
  acc: List(Element(msg)),
) -> List(Element(msg)) {
  case chars {
    [] ->
      case buf {
        [] -> acc
        _ -> [html.text(string.join(list.reverse(buf), "")), ..acc]
      }
    ["{", ..rest] ->
      case take_until_char(rest, "}", []) {
        Some(#(inner, after)) -> {
          let flushed = case buf {
            [] -> acc
            _ -> [html.text(string.join(list.reverse(buf), "")), ..acc]
          }
          highlight_ftl_loop(
            after,
            [],
            [html.span([class("syn-kw")], [html.text("{" <> inner <> "}")]), ..flushed],
          )
        }
        None -> highlight_ftl_loop(rest, ["{", ..buf], acc)
      }
    [c, ..rest] -> highlight_ftl_loop(rest, [c, ..buf], acc)
  }
}

// --- Gleam & Rust ---

fn highlight_gleam_or_rust(lang: String, line: String) -> List(Element(msg)) {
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
    ["'", c, ..rest] if lang == "rust" || lang == "rs" ->
      case is_ident_start(c) {
        True -> {
          let #(lt_chars, remaining) = take_ident(rest, [c, "'"])
          let lt = string.join(list.reverse(lt_chars), "")
          tokenize_loop(
            remaining,
            lang,
            [html.span([class("syn-num")], [html.text(lt)]), ..acc],
          )
        }
        False -> tokenize_loop([c, ..rest], lang, [html.text("'"), ..acc])
      }
    [c, ..rest] ->
      case is_ident_start(c) {
        True -> {
          let #(word_chars, remaining) = take_ident(rest, [c])
          let word = string.join(list.reverse(word_chars), "")
          let #(node, next_remaining) = classify_word(word, remaining, lang)
          tokenize_loop(next_remaining, lang, [node, ..acc])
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
      case c == "\"" || c == "'" || is_ident_start(c) || is_digit(c) {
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

fn classify_word(
  word: String,
  remaining: List(String),
  lang: String,
) -> #(Element(msg), List(String)) {
  let is_rust = lang == "rust" || lang == "rs"
  let is_kw = case is_rust {
    True ->
      list.contains(
        [
          "pub", "fn", "struct", "enum", "impl", "trait", "let", "mut",
          "match", "if", "else", "use", "const", "return", "for", "in",
          "where", "type", "mod", "async", "await", "self", "unsafe", "move",
          "ref", "crate", "super", "dyn", "static", "loop", "while", "break",
          "continue",
        ],
        word,
      )
    False ->
      list.contains(
        [
          "pub", "fn", "type", "import", "let", "case", "const", "use", "as",
          "if", "else", "opaque", "assert", "todo", "panic", "echo",
        ],
        word,
      )
  }

  case is_kw {
    True -> #(html.span([class("syn-kw")], [html.text(word)]), remaining)
    False ->
      case word == "true" || word == "false" {
        True -> #(html.span([class("syn-num")], [html.text(word)]), remaining)
        False ->
          case is_rust, remaining {
            True, ["!", ..after_bang] -> #(
              html.span([class("syn-fn")], [html.text(word <> "!")]),
              after_bang,
            )
            _, _ ->
              case is_uppercase_start(word) {
                True -> #(
                  html.span([class("syn-ty")], [html.text(word)]),
                  remaining,
                )
                False ->
                  case remaining {
                    ["(", ..] -> #(
                      html.span([class("syn-fn")], [html.text(word)]),
                      remaining,
                    )
                    _ -> #(html.text(word), remaining)
                  }
              }
          }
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
  let without_outer = case
    string.ends_with(without_leading, "|")
    && !string.ends_with(without_leading, "\\|")
  {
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
) -> #(Block, String, List(String)) {
  let #(items, texts, remaining) =
    parse_list_items(lines, base_indent, ordered, [], [])
  #(
    ListBlock(ordered: ordered, items: items),
    string.join(list.reverse(texts), " "),
    remaining,
  )
}

fn parse_list_items(
  lines: List(String),
  base_indent: Int,
  ordered: Bool,
  acc: List(ListItem),
  text_acc: List(String),
) -> #(List(ListItem), List(String), List(String)) {
  case lines {
    [] -> #(list.reverse(acc), text_acc, [])
    [line, ..rest] ->
      case string.trim(line) == "" {
        True ->
          case rest {
            [next, ..] ->
              case detect_list_marker(next) {
                Some(#(ni, no, _)) if ni == base_indent && no == ordered ->
                  parse_list_items(rest, base_indent, ordered, acc, text_acc)
                _ -> #(list.reverse(acc), text_acc, rest)
              }
            [] -> #(list.reverse(acc), text_acc, [])
          }
        False ->
          case detect_list_marker(line) {
            Some(#(indent, item_ordered, content))
              if indent == base_indent && item_ordered == ordered
            -> {
              let #(text_parts, sub_blocks, sub_texts, remaining) =
                collect_list_item_body(rest, base_indent, [content], [], [])
              let item_text = string.join(list.reverse(text_parts), " ")
              let item =
                ListItem(
                  inlines: parse_inline(item_text),
                  children: list.reverse(sub_blocks),
                )
              let plain =
                strip_inline_syntax(item_text)
                <> " "
                <> string.join(list.reverse(sub_texts), " ")
              parse_list_items(
                remaining,
                base_indent,
                ordered,
                [item, ..acc],
                [plain, ..text_acc],
              )
            }
            _ -> #(list.reverse(acc), text_acc, [line, ..rest])
          }
      }
  }
}

fn collect_list_item_body(
  lines: List(String),
  parent_indent: Int,
  text_acc: List(String),
  sub_acc: List(Block),
  sub_text_acc: List(String),
) -> #(List(String), List(Block), List(String), List(String)) {
  case lines {
    [] -> #(text_acc, sub_acc, sub_text_acc, [])
    [line, ..rest] -> {
      let trimmed = string.trim(line)
      case trimmed == "" {
        True -> #(text_acc, sub_acc, sub_text_acc, [line, ..rest])
        False ->
          case detect_list_marker(line) {
            Some(#(indent, sub_ordered, _)) if indent > parent_indent -> {
              let #(sub_list, sub_plain, after_sub) =
                parse_list([line, ..rest], indent, sub_ordered)
              collect_list_item_body(
                after_sub,
                parent_indent,
                text_acc,
                [sub_list, ..sub_acc],
                [sub_plain, ..sub_text_acc],
              )
            }
            Some(_) -> #(text_acc, sub_acc, sub_text_acc, [line, ..rest])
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
                    [trimmed, ..text_acc],
                    sub_acc,
                    sub_text_acc,
                  )
                False -> #(text_acc, sub_acc, sub_text_acc, [line, ..rest])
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

fn parse_inline(text: String) -> List(Inline) {
  parse_inline_chars(string.to_graphemes(text), [], [])
}

fn flush_text(buf: List(String), acc: List(Inline)) -> List(Inline) {
  case buf {
    [] -> acc
    _ -> [TextInline(string.join(list.reverse(buf), "")), ..acc]
  }
}

fn parse_inline_chars(
  chars: List(String),
  buf: List(String),
  acc: List(Inline),
) -> List(Inline) {
  case chars {
    [] -> list.reverse(flush_text(buf, acc))

    ["\\", c, ..rest] ->
      case string.contains("\\`*_{}[]()#+-.!|", c) {
        True -> parse_inline_chars(rest, [c, ..buf], acc)
        False -> parse_inline_chars(rest, [c, "\\", ..buf], acc)
      }

    ["`", ..rest] ->
      case take_until_char(rest, "`", []) {
        Some(#(code_text, after)) -> {
          let next_acc = [CodeInline(code_text), ..flush_text(buf, acc)]
          parse_inline_chars(after, [], next_acc)
        }
        None -> parse_inline_chars(rest, ["`", ..buf], acc)
      }

    ["[", ..rest] ->
      case parse_link(rest) {
        Some(#(label_raw, href_raw, after)) -> {
          let link_node =
            LinkInline(children: parse_inline(label_raw), raw_href: href_raw)
          let next_acc = [link_node, ..flush_text(buf, acc)]
          parse_inline_chars(after, [], next_acc)
        }
        None -> parse_inline_chars(rest, ["[", ..buf], acc)
      }

    ["*", "*", ..rest] ->
      case take_until_double_star(rest, []) {
        Some(#(bold_raw, after)) -> {
          let next_acc = [
            StrongInline(parse_inline(bold_raw)),
            ..flush_text(buf, acc)
          ]
          parse_inline_chars(after, [], next_acc)
        }
        None -> parse_inline_chars(rest, ["*", "*", ..buf], acc)
      }

    ["*", next_c, ..rest] if next_c != " " && next_c != "*" ->
      case take_until_single_star([next_c, ..rest], []) {
        Some(#(em_raw, after)) -> {
          let next_acc = [
            EmInline(parse_inline(em_raw)),
            ..flush_text(buf, acc)
          ]
          parse_inline_chars(after, [], next_acc)
        }
        None -> parse_inline_chars([next_c, ..rest], ["*", ..buf], acc)
      }

    [c, ..rest] -> parse_inline_chars(rest, [c, ..buf], acc)
  }
}

fn take_until_char(
  chars: List(String),
  target: String,
  acc: List(String),
) -> Option(#(String, List(String))) {
  case chars {
    [] -> None
    [c, ..rest] if c == target ->
      Some(#(string.join(list.reverse(acc), ""), rest))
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

fn rewrite_href(raw: String, cfg: RenderConfig(msg)) -> #(String, Bool) {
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
              #(cfg.repo_url <> kind <> repo_path, True)
            }
            False -> {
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
                  #(
                    cfg.docs_prefix <> "/" <> cleaned <> "/" <> fragment_part,
                    False,
                  )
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
  |> strip_markdown_links
}

fn strip_markdown_links(raw: String) -> String {
  strip_links_loop(string.to_graphemes(raw), [])
}

fn strip_links_loop(chars: List(String), acc: List(String)) -> String {
  case chars {
    [] -> string.join(list.reverse(acc), "")
    ["[", ..rest] ->
      case parse_link(rest) {
        Some(#(label, _, after)) ->
          strip_links_loop(after, [label, ..acc])
        None -> strip_links_loop(rest, ["[", ..acc])
      }
    [c, ..rest] -> strip_links_loop(rest, [c, ..acc])
  }
}
