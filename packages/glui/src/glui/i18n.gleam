import gleam/dict.{type Dict}
import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/result
import gleam/string
import glui
import glui/internal/i18n_numbers as numbers
import glui/internal/i18n_pattern as pattern
import glui/internal/sub
import glui/json

pub opaque type Locale {
  Locale(
    tag: String,
    language: String,
    script: Option(String),
    region: Option(String),
    variants: List(String),
    extensions: List(#(String, List(String))),
    private_use: List(String),
  )
}

pub type ParseError {
  EmptyTag
  InvalidSubtag(String)
  InvalidStructure(String)
}

pub fn en() -> Locale {
  Locale("en", "en", None, None, [], [], [])
}

fn alpha(part: String) -> Bool {
  list.all(string.to_graphemes(part), fn(c) {
    string.contains("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ", c)
  })
}

fn subtag(part: String) -> Result(String, ParseError) {
  let size = string.code_unit_size(part)
  case
    size >= 1
    && size <= 8
    && list.all(string.to_graphemes(part), fn(c) {
      string.contains(
        "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789",
        c,
      )
    })
  {
    True -> Ok(string.lowercase(part))
    False -> Error(InvalidSubtag(part))
  }
}

/// Parse a language-led BCP 47 tag, without POSIX syntax or extlangs.
pub fn parse(value: String) -> Result(Locale, ParseError) {
  case value {
    "" -> Error(EmptyTag)
    _ -> {
      use parts <- result.try(list.try_map(string.split(value, "-"), subtag))
      case parts {
        [language, ..rest] -> {
          let size = string.length(language)
          case size >= 2 && size != 4 && alpha(language) {
            False -> Error(InvalidSubtag(language))
            True -> parse_base(language, rest)
          }
        }
        [] -> Error(EmptyTag)
      }
    }
  }
}

fn parse_base(language, parts) {
  let #(script, rest) = case parts {
    [part, ..tail] ->
      case string.length(part) == 4 && alpha(part) {
        True -> #(Some(string.capitalise(part)), tail)
        False -> #(None, parts)
      }
    [] -> #(None, [])
  }
  let #(region, rest) = case rest {
    [part, ..tail] -> {
      let size = string.length(part)
      case size == 2 && alpha(part) || size == 3 && numbers.digits(part) {
        True -> #(Some(string.uppercase(part)), tail)
        False -> #(None, rest)
      }
    }
    [] -> #(None, [])
  }
  let #(variants, rest) =
    list.split_while(rest, fn(part) {
      let size = string.length(part)
      size >= 5 || size == 4 && numbers.digits(string.slice(part, 0, 1))
    })
  case list.unique(variants) == variants {
    False -> Error(InvalidStructure("duplicate variant"))
    True -> {
      use #(extensions, private_use) <- result.try(parse_extensions(rest, []))
      let base = base_locale(language, script, region, variants)
      case rest {
        [] -> Ok(base)
        _ ->
          Ok(
            Locale(
              ..base,
              tag: string.join([base.tag, ..rest], "-"),
              extensions: extensions,
              private_use: private_use,
            ),
          )
      }
    }
  }
}

fn parse_extensions(parts, acc) {
  case parts {
    [] -> Ok(#(list.reverse(acc), []))
    ["x"] -> Error(InvalidStructure("empty private use"))
    ["x", ..private_use] -> Ok(#(list.reverse(acc), private_use))
    [key, ..tail] -> {
      let #(values, rest) =
        list.split_while(tail, fn(s) { string.length(s) > 1 })
      case string.length(key), values, list.key_find(acc, key) {
        1, [], _ -> Error(InvalidStructure("empty extension " <> key))
        1, _, Ok(_) -> Error(InvalidStructure("duplicate extension " <> key))
        1, _, Error(_) -> parse_extensions(rest, [#(key, values), ..acc])
        _, _, _ -> Error(InvalidSubtag(key))
      }
    }
  }
}

fn base_locale(language, script, region, variants) {
  let parts = case region {
    Some(r) -> [r, ..variants]
    None -> variants
  }
  let parts = case script {
    Some(s) -> [s, ..parts]
    None -> parts
  }
  Locale(
    string.join([language, ..parts], "-"),
    language,
    script,
    region,
    variants,
    [],
    [],
  )
}

fn base(value: Locale) -> Locale {
  case value.extensions, value.private_use {
    [], [] -> value
    _, _ ->
      base_locale(value.language, value.script, value.region, value.variants)
  }
}

pub fn from_host(value: String) -> Result(Locale, ParseError) {
  let raw = value |> before(":") |> before(".") |> before("@") |> string.trim
  case string.lowercase(raw) {
    "" | "c" | "posix" -> Error(EmptyTag)
    _ -> parse(string.replace(raw, "_", "-"))
  }
}

pub fn from_host_list(value: String) -> List(Locale) {
  let entries = case string.trim(value) {
    "LANGUAGE=" <> entries -> entries
    entries -> entries
  }
  list.filter_map(string.split(entries, ":"), from_host)
}

pub fn script(value: Locale) -> Option(String) {
  value.script
}

pub fn region(value: Locale) -> Option(String) {
  value.region
}

pub fn variants(value: Locale) -> List(String) {
  value.variants
}

pub fn extension(value: Locale, key: String) -> Option(List(String)) {
  option.from_result(list.key_find(value.extensions, string.lowercase(key)))
}

pub fn numbering_system(value: Locale) -> Option(String) {
  case extension(value, "u") {
    Some(parts) ->
      case list.drop_while(parts, fn(s) { s != "nu" }) {
        [_, system, ..] ->
          case string.length(system) >= 3 {
            True -> Some(system)
            False -> None
          }
        _ -> None
      }
    None -> None
  }
}

/// Resource lookup ignores extensions and private use, never sibling regions.
pub fn fallbacks(value: Locale) -> List(Locale) {
  let value = base(value)
  let lang = value.language
  let bare = base_locale(lang, None, None, [])
  let parents = case value.script, value.region {
    Some(s), Some(_) -> [base_locale(lang, Some(s), None, []), bare]
    Some(_), None -> [bare]
    None, Some("TW") | None, Some("HK") | None, Some("MO") if lang == "zh" -> [
      base_locale(lang, Some("Hant"), None, []),
      bare,
    ]
    None, Some("CN") | None, Some("SG") if lang == "zh" -> [
      base_locale(lang, Some("Hans"), None, []),
      bare,
    ]
    None, Some(_) -> [bare]
    None, None -> []
  }
  variant_chain(value, value.variants, [], parents)
}

fn variant_chain(value: Locale, remaining, prefix, parents) {
  case remaining {
    [] -> [value, ..parents]
    [part, ..rest] -> {
      let parent =
        base_locale(
          value.language,
          value.script,
          value.region,
          list.reverse(prefix),
        )
      variant_chain(value, rest, [part, ..prefix], [parent, ..parents])
    }
  }
}

fn select_locale(preferred, supported) {
  list.find_map(preferred, fn(wanted) {
    list.find_map(fallbacks(wanted), fn(candidate) {
      use found <- result.map(
        list.find(supported, fn(item) { base(item).tag == candidate.tag }),
      )
      #(found, wanted)
    })
  })
}

pub fn negotiate(
  preferred: List(Locale),
  supported: List(Locale),
) -> Option(Locale) {
  case select_locale(preferred, supported) {
    Ok(#(found, _)) -> Some(found)
    Error(_) -> None
  }
}

/// Built-in widget text and accessible names. Pass to `*_localized` functions;
/// `apply` sets language and direction but does not rewrite rendered strings.
/// Override individual fields with `Labels(..english(), no_records: "No items")`.
/// Templates use `format`: `{title}` for surfaces and columns, `{title}` and
/// `{value}` for controls, and `{title}` and `{message}` for notifications.
pub type Labels {
  Labels(
    select_placeholder: String,
    control_value: String,
    breadcrumb: String,
    notification: String,
    close_notification: String,
    close_surface: String,
    previous_group: String,
    next_group: String,
    no_records: String,
    data_rows: String,
    select: String,
    sort: String,
    sort_ascending: String,
    sort_descending: String,
    resize_column: String,
    pagination: String,
    first_page: String,
    previous_page: String,
    next_page: String,
    last_page: String,
    empty_tree: String,
    not_found: String,
    invalid_path: String,
    permission_denied: String,
    timeout: String,
    already_exists: String,
    invalid_desktop_response: String,
    menu_bar: String,
    markdown_image: String,
    markdown_quote: String,
    markdown_code: String,
    markdown_table: String,
    invalid_markdown: String,
  )
}

/// The default catalog for widgets and errors.
pub fn english() -> Labels {
  Labels(
    select_placeholder: "Please select",
    control_value: "{title}: {value}",
    breadcrumb: "Breadcrumb navigation",
    notification: "{title}. {message}",
    close_notification: "Close notification",
    close_surface: "Close {title}",
    previous_group: "Previous group",
    next_group: "Next group",
    no_records: "No records",
    data_rows: "Data rows",
    select: "Select",
    sort: "{title}, toggle sort",
    sort_ascending: "{title}, ascending, toggle sort",
    sort_descending: "{title}, descending, toggle sort",
    resize_column: "Resize {title} column using the left and right arrow keys",
    pagination: "Pagination",
    first_page: "First page",
    previous_page: "Previous page",
    next_page: "Next page",
    last_page: "Last page",
    empty_tree: "No folders",
    not_found: "Not found",
    invalid_path: "Invalid path",
    permission_denied: "Permission denied",
    timeout: "Request timed out",
    already_exists: "Already exists",
    invalid_desktop_response: "Invalid native desktop response",
    menu_bar: "Menu bar",
    markdown_image: "[Image: {title}]",
    markdown_quote: "Block quote",
    markdown_code: "Code or plain text",
    markdown_table: "Table",
    invalid_markdown: "Invalid Markdown document",
  )
}

/// Simplified Chinese widget and error messages.
pub fn chinese() -> Labels {
  Labels(
    select_placeholder: "请选择",
    control_value: "{title}：{value}",
    breadcrumb: "面包屑导航",
    notification: "{title}。{message}",
    close_notification: "关闭通知",
    close_surface: "关闭 {title}",
    previous_group: "上一组",
    next_group: "下一组",
    no_records: "没有记录",
    data_rows: "数据行",
    select: "选择",
    sort: "{title}，切换排序",
    sort_ascending: "{title}，升序，切换排序",
    sort_descending: "{title}，降序，切换排序",
    resize_column: "调整{title}列宽；使用左右方向键",
    pagination: "分页",
    first_page: "首页",
    previous_page: "上一页",
    next_page: "下一页",
    last_page: "末页",
    empty_tree: "没有目录",
    not_found: "未找到",
    invalid_path: "路径无效",
    permission_denied: "权限不足",
    timeout: "请求超时",
    already_exists: "已存在",
    invalid_desktop_response: "原生桌面响应无效",
    menu_bar: "菜单栏",
    markdown_image: "[图片：{title}]",
    markdown_quote: "引用",
    markdown_code: "代码或纯文本",
    markdown_table: "表格",
    invalid_markdown: "Markdown 文档无效",
  )
}

/// Match the primary language, falling back to English for unsupported locales.
pub fn labels(value: Locale) -> Labels {
  case value.language {
    "zh" -> chinese()
    _ -> english()
  }
}

/// Logical reading and layout direction.
pub type Direction {
  LeftToRight
  RightToLeft
  Auto
}

/// A cardinal plural category. Always provide an `other` message as fallback.
pub type Plural {
  Zero
  One
  Two
  Few
  Many
  Other
}

/// Normalize a BCP 47 or POSIX locale tag. Language is lowercase; language
/// matching ignores region. Empty tags, `C`, and `POSIX` fall back to `en`.
pub fn locale(value: String) -> Locale {
  case from_host(value) {
    Ok(parsed) if parsed.language != "und" -> parsed
    _ -> en()
  }
}

fn before(value: String, delimiter: String) -> String {
  case string.split_once(value, delimiter) {
    Ok(#(left, _)) -> left
    Error(_) -> value
  }
}

/// The normalized, case-insensitive language tag, including region if present.
pub fn tag(value: Locale) -> String {
  value.tag
}

/// The primary language subtag, for selecting a translation catalog.
pub fn language(value: Locale) -> String {
  value.language
}

/// Infer reading direction from an explicit script or the primary language.
pub fn direction(value: Locale) -> Direction {
  case value.script {
    Some("Arab")
    | Some("Hebr")
    | Some("Thaa")
    | Some("Nkoo")
    | Some("Adlm")
    | Some("Syrc") -> RightToLeft
    None ->
      case value.language {
        "ar"
        | "fa"
        | "he"
        | "iw"
        | "ur"
        | "ps"
        | "dv"
        | "yi"
        | "ckb"
        | "sd"
        | "ug" -> RightToLeft
        _ -> LeftToRight
      }
    _ -> LeftToRight
  }
}

/// Inherit locale and its reading direction on this UI subtree. Apply to the
/// root for a locale switch; nested nodes may opt into a different language.
pub fn apply(node: glui.Node(msg), value: Locale) -> glui.Node(msg) {
  with_locale(node, value)
}

pub fn apply_translator(
  node: glui.Node(msg),
  value: Translator,
) -> glui.Node(msg) {
  with_locale(node, value.active)
}

pub fn with_locale(node: glui.Node(msg), value: Locale) -> glui.Node(msg) {
  node |> glui.attr("locale", tag(value)) |> with_direction(direction(value))
}

/// Override the reading direction of a subtree independently of its language.
pub fn with_direction(
  node: glui.Node(msg),
  value: Direction,
) -> glui.Node(msg) {
  glui.attr(node, "direction", case value {
    LeftToRight -> "ltr"
    RightToLeft -> "rtl"
    Auto -> "auto"
  })
}

/// Override inherited contrast. Leave this unset to follow the host setting.
pub fn high_contrast(node: glui.Node(msg), enabled: Bool) -> glui.Node(msg) {
  glui.attr(node, "contrast", case enabled {
    True -> "high"
    False -> "normal"
  })
}

/// Receive the host locale at app startup, including `GLUI_LOCALE` overrides.
pub fn system_locale(
  then: fn(Locale) -> msg,
) -> sub.Subscription(msg, source, event) {
  sub.Platform("locale", fn(value) { then(locale(value)) })
}

/// Receive the host high-contrast preference (`GLUI_HIGH_CONTRAST` on
/// hosts without a system preference), independently of the app override.
pub fn system_contrast(
  then: fn(Bool) -> msg,
) -> sub.Subscription(msg, source, event) {
  sub.Platform("contrast", fn(value) { then(value == "high") })
}

pub fn plural(value: Locale, count: Int) -> Plural {
  plural_cardinal(value, count)
}

pub fn plural_cardinal(value: Locale, count: Int) -> Plural {
  // Reduce before taking an absolute value, including for the smallest Int.
  let last = int.absolute_value(count % 10)
  let hundreds = int.absolute_value(count % 100)
  let one = count == 1 || count == -1
  case value.language {
    "zh" | "id" | "ja" | "ko" | "vi" | "th" | "ms" -> Other
    "ar" ->
      case count {
        0 -> Zero
        1 | -1 -> One
        2 | -2 -> Two
        _ if hundreds >= 3 && hundreds <= 10 -> Few
        _ if hundreds >= 11 -> Many
        _ -> Other
      }
    "pl" if one -> One
    "ru" | "uk" | "be" | "pl" ->
      case last {
        1 if hundreds != 11 && value.language != "pl" -> One
        2 | 3 | 4 if hundreds < 12 || hundreds > 14 -> Few
        _ -> Many
      }
    "cs" | "sk" if count >= -4 && count <= -2 || count >= 2 && count <= 4 -> Few
    "fr" | "pt" | "es" | "it" | "ca" if count != 0 && count % 1_000_000 == 0 ->
      Many
    "pt" if count == 0 && value.region != Some("PT") -> One
    "fr" | "fa" | "hi" if count == 0 -> One
    "ro" if count == 0 || hundreds >= 2 && hundreds <= 19 -> Few
    _ if one -> One
    _ -> Other
  }
}

/// Substitute `{name}` variables. Missing variables remain visible; substituted
/// text is not interpreted as another placeholder. Use simple names without braces.
pub fn format(pattern: String, values: List(#(String, String))) -> String {
  case string.split(pattern, "{") {
    [] -> pattern
    [head, ..parts] ->
      [head, ..list.map(parts, fn(part) { substitute(part, values) })]
      |> string.concat()
  }
}

fn substitute(part: String, values: List(#(String, String))) -> String {
  case string.split_once(part, "}") {
    Ok(#(name, tail)) ->
      case list.key_find(values, name) {
        Ok(value) -> value <> tail
        Error(_) -> "{" <> part
      }
    Error(_) -> "{" <> part
  }
}

/// Render a cardinal message, supplying the formatted `{count}` variable.
/// Missing categories use the provided `other` message.
pub fn plural_text(
  value: Locale,
  count: Int,
  forms: List(#(Plural, String)),
  other: String,
) -> String {
  let pattern = case list.key_find(forms, plural(value, count)) {
    Ok(pattern) -> pattern
    Error(_) -> other
  }
  format(pattern, [#("count", format_int(value, count))])
}

pub fn plural_ordinal(value: Locale, count: Int) -> Plural {
  let h = int.absolute_value(count % 100)
  let last = h % 10
  case value.language, count {
    "en", _ if last == 1 && h != 11 -> One
    "en", _ if last == 2 && h != 12 -> Two
    "en", _ if last == 3 && h != 13 -> Few
    "fr", 1 | "fr", -1 | "hi", 1 | "hi", -1 -> One
    "it", 8
    | "it", -8
    | "it", 11
    | "it", -11
    | "it", 80
    | "it", -80
    | "it", 800
    | "it", -800
    -> Many
    "sv", _ if { last == 1 || last == 2 } && h != 11 && h != 12 -> One
    "uk", _ if last == 3 && h != 13 -> Few
    "hi", 2 | "hi", -2 | "hi", 3 | "hi", -3 -> Two
    "hi", 4 | "hi", -4 -> Few
    "hi", 6 | "hi", -6 -> Many
    _, _ -> Other
  }
}

fn number_style(value: Locale) {
  numbers.style(value.language, value.region, numbering_system(value))
}

pub fn format_int(value: Locale, number: Int) -> String {
  numbers.format(number_style(value), int.to_string(number), "")
}

pub fn format_decimal(value: Locale, decimal: String) -> String {
  case numbers.decimal(decimal) {
    Ok(#(integer, fraction)) ->
      numbers.format(number_style(value), integer, fraction)
    Error(_) -> decimal
  }
}

pub type Arg {
  Text(String)
  Integer(Int)
  Decimal(String)
  Select(String)
}

pub type Message {
  Pattern(String)
  Cardinal(
    argument: String,
    exact: List(#(Int, Message)),
    forms: List(#(Plural, Message)),
    other: Message,
  )
  Ordinal(
    argument: String,
    exact: List(#(Int, Message)),
    forms: List(#(Plural, Message)),
    other: Message,
  )
  SelectMessage(
    argument: String,
    cases: List(#(String, Message)),
    other: Message,
  )
}

pub type CatalogError {
  DuplicateKey(String)
  DuplicateLocale(String)
  LocaleMismatch(expected: String, actual: String)
  InvalidPattern(key: String, reason: String)
  NestingTooDeep(key: String)
  InvalidJson(String)
  InvalidEntry(key: String, reason: String)
}

pub type RenderError {
  MissingKey(String)
  MissingArg(key: String, name: String)
  InvalidArg(key: String, name: String, expected: String)
}

pub type Resolved {
  Resolved(text: String, locale: Locale)
}

type Rule {
  CardinalRule
  OrdinalRule
}

type CompiledMessage {
  Segments(List(pattern.Segment))
  Count(
    Rule,
    String,
    List(#(Int, CompiledMessage)),
    List(#(Plural, CompiledMessage)),
    CompiledMessage,
  )
  Choice(String, List(#(String, CompiledMessage)), CompiledMessage)
}

pub opaque type Catalog {
  Catalog(locale: Locale, entries: Dict(String, CompiledMessage))
}

pub fn empty_catalog(locale: Locale) -> Catalog {
  Catalog(locale, dict.new())
}

pub fn catalog_locale(value: Catalog) -> Locale {
  value.locale
}

pub fn catalog(
  locale: Locale,
  entries: List(#(String, Message)),
) -> Result(Catalog, CatalogError) {
  use compiled <- result.map(
    list.try_fold(entries, dict.new(), fn(acc, entry) {
      let #(key, message) = entry
      case dict.has_key(acc, key) {
        True -> Error(DuplicateKey(key))
        False -> {
          use compiled <- result.map(compile(key, message, 0))
          dict.insert(acc, key, compiled)
        }
      }
    }),
  )
  Catalog(locale, compiled)
}

const max_depth = 8

fn compile(
  key: String,
  message: Message,
  depth: Int,
) -> Result(CompiledMessage, CatalogError) {
  case message {
    _ if depth > max_depth -> Error(NestingTooDeep(key))
    Pattern(source) ->
      pattern.compile(source)
      |> result.map_error(InvalidPattern(key, _))
      |> result.map(Segments)
    SelectMessage(name, cases, other) -> {
      use cases <- result.try(compile_branches(key, cases, depth + 1))
      use other <- result.map(compile(key, other, depth + 1))
      Choice(name, cases, other)
    }
    Cardinal(name, exact, forms, other) | Ordinal(name, exact, forms, other) -> {
      let rule = case message {
        Cardinal(..) -> CardinalRule
        _ -> OrdinalRule
      }
      use exact <- result.try(compile_branches(key, exact, depth + 1))
      use forms <- result.try(compile_branches(key, forms, depth + 1))
      use other <- result.map(compile(key, other, depth + 1))
      Count(rule, name, exact, forms, other)
    }
  }
}

fn compile_branches(
  key: String,
  branches: List(#(a, Message)),
  depth: Int,
) -> Result(List(#(a, CompiledMessage)), CatalogError) {
  use branch <- list.try_map(branches)
  use compiled <- result.map(compile(key, branch.1, depth))
  #(branch.0, compiled)
}

fn merge_catalog(base: Catalog, overrides: Catalog) {
  Catalog(base.locale, dict.merge(base.entries, overrides.entries))
}

pub fn overlay(
  base: Catalog,
  overrides: Catalog,
) -> Result(Catalog, CatalogError) {
  let expected = resource_tag(base.locale)
  let actual = resource_tag(overrides.locale)
  case expected == actual {
    True -> Ok(merge_catalog(base, overrides))
    False -> Error(LocaleMismatch(expected, actual))
  }
}

fn resource_tag(value: Locale) {
  base(value).tag
}

pub fn from_json(
  locale: Locale,
  source: String,
) -> Result(Catalog, CatalogError) {
  case json.parse(source) {
    Error(reason) -> Error(InvalidJson(reason))
    Ok(json.Object(fields)) -> {
      use entries <- result.try(
        list.try_map(fields, fn(field) {
          use message <- result.map(decode_message(field.0, field.1, 0))
          #(field.0, message)
        }),
      )
      catalog(locale, entries)
    }
    Ok(_) -> Error(InvalidJson("expected a catalog object"))
  }
}

fn decode_message(
  key: String,
  value: json.Value,
  depth: Int,
) -> Result(Message, CatalogError) {
  case value {
    _ if depth > max_depth -> Error(NestingTooDeep(key))
    json.String(s) -> Ok(Pattern(s))
    json.Object(fields) -> {
      let #(selectors, branches) =
        list.partition(fields, fn(field) {
          field.0 == "plural" || field.0 == "ordinal" || field.0 == "select"
        })
      case selectors, list.key_pop(branches, "other") {
        [#(kind, json.String(name))], Ok(#(fallback, branches)) if name != "" -> {
          use other <- result.try(decode_message(key, fallback, depth + 1))
          use cases <- result.try(
            list.try_map(branches, fn(branch) {
              use child <- result.map(decode_message(key, branch.1, depth + 1))
              #(branch.0, child)
            }),
          )
          case kind {
            "select" -> Ok(SelectMessage(name, cases, other))
            _ -> {
              use #(exact, forms) <- result.map(
                list.try_fold(cases, #([], []), fn(acc, branch) {
                  decode_plural_branch(key, acc, branch)
                }),
              )
              case kind {
                "plural" -> Cardinal(name, exact, forms, other)
                _ -> Ordinal(name, exact, forms, other)
              }
            }
          }
        }
        _, Error(_) -> Error(InvalidEntry(key, "missing other branch"))
        _, _ -> Error(InvalidEntry(key, "expected one string selector"))
      }
    }
    _ -> Error(InvalidEntry(key, "expected a string or message object"))
  }
}

fn decode_plural_branch(key, acc, branch) {
  let #(exact, forms) = acc
  let #(label, child) = branch
  case label {
    "=" <> count -> {
      use number <- result.map(
        int.parse(count)
        |> result.replace_error(InvalidEntry(
          key,
          "invalid exact count " <> label,
        )),
      )
      #([#(number, child), ..exact], forms)
    }
    _ -> {
      use form <- result.map(case label {
        "zero" -> Ok(Zero)
        "one" -> Ok(One)
        "two" -> Ok(Two)
        "few" -> Ok(Few)
        "many" -> Ok(Many)
        _ -> Error(InvalidEntry(key, "unknown plural category " <> label))
      })
      #(exact, [#(form, child), ..forms])
    }
  }
}

pub opaque type Bundle {
  Bundle(
    default: Locale,
    supported: List(Locale),
    catalogs: Dict(String, Catalog),
  )
}

pub fn bundle(
  default: Catalog,
  others: List(Catalog),
) -> Result(Bundle, CatalogError) {
  bundle_with_supported(
    default,
    [default.locale, ..list.map(others, catalog_locale)],
    others,
  )
}

/// Supported locales can be advertised before their catalogs are loaded.
pub fn bundle_with_supported(
  default: Catalog,
  supported: List(Locale),
  others: List(Catalog),
) -> Result(Bundle, CatalogError) {
  use catalogs <- result.map(
    list.try_fold([default, ..others], dict.new(), fn(acc, catalog) {
      let key = resource_tag(catalog.locale)
      case dict.has_key(acc, key) {
        True -> Error(DuplicateLocale(key))
        False -> Ok(dict.insert(acc, key, catalog))
      }
    }),
  )
  Bundle(default.locale, supported, catalogs)
}

pub fn bundle_with_catalog(bundle: Bundle, catalog: Catalog) -> Bundle {
  let key = resource_tag(catalog.locale)
  let installed = case dict.get(bundle.catalogs, key) {
    Ok(existing) -> merge_catalog(existing, catalog)
    Error(_) -> catalog
  }
  Bundle(..bundle, catalogs: dict.insert(bundle.catalogs, key, installed))
}

pub fn supported(bundle: Bundle) -> List(Locale) {
  bundle.supported
}

pub fn default_locale(bundle: Bundle) -> Locale {
  bundle.default
}

pub opaque type Translator {
  Translator(
    bundle: Bundle,
    active: Locale,
    formatting: Locale,
    chain: List(Catalog),
  )
}

pub fn default() -> Translator {
  for_locale(en())
}

pub fn for_locale(locale: Locale) -> Translator {
  let empty = empty_catalog(locale)
  let catalogs = dict.insert(dict.new(), resource_tag(locale), empty)
  Translator(Bundle(locale, [locale], catalogs), locale, locale, [empty])
}

pub fn translator(bundle: Bundle, preferred: List(Locale)) -> Translator {
  let #(active, formatting) =
    select_locale(preferred, bundle.supported)
    |> result.unwrap(#(bundle.default, bundle.default))
  selected(bundle, active, formatting)
}

fn selected(bundle: Bundle, active: Locale, formatting: Locale) -> Translator {
  let keys = list.map(fallbacks(active), tag)
  let fallback = resource_tag(bundle.default)
  let keys = case list.contains(keys, fallback) {
    True -> keys
    False -> list.append(keys, [fallback])
  }
  let chain = list.filter_map(keys, dict.get(bundle.catalogs, _))
  Translator(bundle, active, formatting, chain)
}

pub fn reselect(value: Translator, preferred: List(Locale)) -> Translator {
  translator(value.bundle, preferred)
}

pub fn with_overlay(value: Translator, overrides: Catalog) -> Translator {
  selected(
    bundle_with_catalog(value.bundle, overrides),
    value.active,
    value.formatting,
  )
}

pub fn active_locale(value: Translator) -> Locale {
  value.active
}

pub fn formatting_locale(value: Translator) -> Locale {
  value.formatting
}

pub fn active_direction(value: Translator) -> Direction {
  direction(value.active)
}

type Context {
  Context(
    key: String,
    args: List(#(String, Arg)),
    rules: Locale,
    formatting: Locale,
  )
}

pub fn render(
  value: Translator,
  key: String,
  args: List(#(String, Arg)),
) -> Result(Resolved, RenderError) {
  let found =
    list.find_map(value.chain, fn(catalog) {
      use message <- result.map(dict.get(catalog.entries, key))
      #(catalog.locale, message)
    })
  case found {
    Error(_) -> Error(MissingKey(key))
    Ok(#(locale, message)) -> {
      let formatting = case locale.language == value.formatting.language {
        True -> value.formatting
        False -> locale
      }
      use rendered <- result.map(evaluate(
        Context(key, args, locale, formatting),
        message,
      ))
      Resolved(rendered, locale)
    }
  }
}

fn argument(ctx: Context, name: String) {
  list.key_find(ctx.args, name)
  |> result.replace_error(MissingArg(ctx.key, name))
}

fn evaluate(
  ctx: Context,
  message: CompiledMessage,
) -> Result(String, RenderError) {
  case message {
    Segments(parts) -> interpolate(ctx, parts)
    Choice(name, cases, other) -> {
      use arg <- result.try(argument(ctx, name))
      case arg {
        Select(label) ->
          evaluate(ctx, result.unwrap(list.key_find(cases, label), other))
        _ -> Error(InvalidArg(ctx.key, name, "select"))
      }
    }
    Count(rule, name, exact, forms, other) -> {
      use arg <- result.try(argument(ctx, name))
      use #(count, integral) <- result.try(
        operand(arg)
        |> result.replace_error(InvalidArg(ctx.key, name, "number")),
      )
      let matched = case integral {
        True -> list.key_find(exact, count)
        False -> Error(Nil)
      }
      case matched {
        Ok(branch) -> evaluate(ctx, branch)
        Error(_) -> {
          let form = case rule {
            CardinalRule -> plural_cardinal(ctx.rules, count)
            OrdinalRule -> plural_ordinal(ctx.rules, count)
          }
          evaluate(ctx, result.unwrap(list.key_find(forms, form), other))
        }
      }
    }
  }
}

/// Decimal categories use the integer part; exact matches require a zero fraction.
fn operand(arg: Arg) {
  case arg {
    Integer(n) -> Ok(#(n, True))
    Decimal(s) -> {
      use #(whole, fraction) <- result.try(numbers.decimal(s))
      use n <- result.map(int.parse(whole))
      #(n, string.replace(fraction, "0", "") == "")
    }
    _ -> Error(Nil)
  }
}

fn interpolate(
  ctx: Context,
  parts: List(pattern.Segment),
) -> Result(String, RenderError) {
  use strings <- result.map(
    list.try_map(parts, fn(part) {
      case part {
        pattern.Literal(s) -> Ok(s)
        pattern.Variable(name) -> {
          use arg <- result.try(argument(ctx, name))
          case arg {
            Text(s) | Select(s) -> Ok(s)
            Integer(n) -> Ok(format_int(ctx.formatting, n))
            Decimal(s) -> Ok(format_decimal(ctx.formatting, s))
          }
        }
      }
    }),
  )
  string.concat(strings)
}

pub fn text(
  value: Translator,
  key: String,
  args: List(#(String, Arg)),
) -> String {
  case render(value, key, args) {
    Ok(resolved) -> resolved.text
    Error(_) -> "⟦" <> key <> "⟧"
  }
}

pub fn text_or(
  value: Translator,
  key: String,
  fallback: String,
  args: List(#(String, Arg)),
) -> String {
  case render(value, key, args) {
    Ok(resolved) -> resolved.text
    Error(MissingKey(_)) ->
      case pattern.compile(fallback) {
        Ok(parts) ->
          interpolate(
            Context(key, args, value.formatting, value.formatting),
            parts,
          )
          |> result.unwrap(fallback)
        Error(_) -> fallback
      }
    Error(_) -> "⟦" <> key <> "⟧"
  }
}
