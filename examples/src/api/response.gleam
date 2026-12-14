//// Formatting and redaction shared by the structured and plain response views.

import gleam/int
import gleam/list
import gleam/string
import glui/json

/// Display-ready response body. `note` explains limits and JSON decode failures.
pub type Body {
  Body(kind: String, lines: List(String), note: String)
}

type Lines {
  Lines(remaining: Int, reversed: List(String))
}

const line_limit = 400

const replacement = "[已隐藏]"

/// Recognizes common credential field names in headers, query strings and JSON.
pub fn private_name(name: String) -> Bool {
  let name =
    name
    |> string.lowercase
    |> string.replace("-", "")
    |> string.replace("_", "")
  case name {
    "authorization"
    | "proxyauthorization"
    | "cookie"
    | "setcookie"
    | "password"
    | "passwd"
    | "secret"
    | "clientsecret"
    | "credentials"
    | "apikey"
    | "xapikey"
    | "token"
    | "accesstoken"
    | "refreshtoken"
    | "idtoken"
    | "xauthtoken"
    | "sessiontoken"
    | "sessionid" -> True
    _ -> False
  }
}

/// Collects credentials from common JSON fields so a server echo does not
/// disclose them under a different response field name.
pub fn json_secrets(body: String) -> List(String) {
  case json.parse(body) {
    Ok(value) -> collect_secrets(value, [])
    Error(_) -> []
  }
}

fn collect_secrets(value: json.Value, found: List(String)) -> List(String) {
  case value {
    json.Object(fields) ->
      list.fold(fields, found, fn(found, field) {
        case private_name(field.0), field.1 {
          True, json.String(value) if value != "" -> [value, ..found]
          _, value -> collect_secrets(value, found)
        }
      })
    json.Array(values) ->
      list.fold(values, found, fn(found, value) {
        collect_secrets(value, found)
      })
    _ -> found
  }
}

/// Provides bounded, readable JSON or text without repeating parsing errors or
/// known submitted credentials. Oversize text is not inspected as JSON.
pub fn format(
  body: String,
  declares_json: Bool,
  secrets: List(String),
) -> Body {
  case body, string.code_unit_size(body) <= 65_536, list.length(secrets) <= 64 {
    "", _, _ -> Body("空响应", [], "服务器未返回正文。")
    _, False, _ -> Body("正文过大", [], "超过 64 KiB，未在此处显示正文。")
    _, _, False -> Body("正文已隐藏", [], "请求包含大量敏感值，为避免回显，不显示响应正文。")
    _, True, True ->
      case json.parse(body) {
        Ok(value) -> {
          let output =
            pretty(value, secrets, 0, "", "", Lines(line_limit + 1, []))
          limit_lines("JSON", list.reverse(output.reversed), "")
        }
        Error(_) if declares_json ->
          Body("JSON 无法解析", [], "服务器声明了 JSON，但正文格式或数值不受支持。为避免回显敏感字段，未显示原文。")
        Error(_) ->
          limit_lines("文本", body |> scrub(secrets) |> string.split("\n"), "")
      }
  }
}

fn limit_lines(kind: String, lines: List(String), note: String) -> Body {
  case list.length(lines) > line_limit {
    True -> Body(kind, list.take(lines, line_limit), "仅显示正文的前 400 行。 " <> note)
    False -> Body(kind, lines, note)
  }
}

fn scrub(text: String, secrets: List(String)) -> String {
  case secrets {
    [] -> text
    ["", ..rest] -> scrub(text, rest)
    [secret, ..rest] -> {
      let text = string.replace(text, secret, replacement)
      case string.code_unit_size(text) > 131_072 {
        True -> replacement
        False -> scrub(text, rest)
      }
    }
  }
}

fn push(lines: Lines, line: String) -> Lines {
  case lines.remaining {
    0 -> lines
    _ -> Lines(lines.remaining - 1, [line, ..lines.reversed])
  }
}

fn pretty(
  value: json.Value,
  secrets: List(String),
  depth: Int,
  prefix: String,
  suffix: String,
  lines: Lines,
) -> Lines {
  let indent = string.repeat("  ", depth)
  case value {
    json.Array([_, ..] as values) -> {
      let lines = push(lines, indent <> prefix <> "[")
      let lines = array_lines(values, secrets, depth + 1, lines)
      push(lines, indent <> "]" <> suffix)
    }
    json.Object([_, ..] as fields) -> {
      let lines = push(lines, indent <> prefix <> "{")
      let lines = object_lines(fields, secrets, depth + 1, lines)
      push(lines, indent <> "}" <> suffix)
    }
    json.String(value) ->
      push(
        lines,
        indent
          <> prefix
          <> json.encode(json.String(scrub(value, secrets)))
          <> suffix,
      )
    _ -> push(lines, indent <> prefix <> json.encode(value) <> suffix)
  }
}

fn array_lines(
  values: List(json.Value),
  secrets: List(String),
  depth: Int,
  lines: Lines,
) -> Lines {
  case values, lines.remaining {
    [], _ | _, 0 -> lines
    [first, ..rest], _ ->
      array_lines(
        rest,
        secrets,
        depth,
        pretty(first, secrets, depth, "", comma(rest), lines),
      )
  }
}

fn object_lines(
  fields: List(#(String, json.Value)),
  secrets: List(String),
  depth: Int,
  lines: Lines,
) -> Lines {
  case fields, lines.remaining {
    [], _ | _, 0 -> lines
    [#(name, value), ..rest], _ -> {
      let value = case private_name(name) {
        True -> json.String(replacement)
        False -> value
      }
      let prefix = json.encode(json.String(scrub(name, secrets))) <> ": "
      object_lines(
        rest,
        secrets,
        depth,
        pretty(value, secrets, depth, prefix, comma(rest), lines),
      )
    }
  }
}

fn comma(items: List(a)) -> String {
  case items {
    [] -> ""
    _ -> ","
  }
}

/// Returns the visible status and whether this response is in an error class.
pub fn status(code: Int) -> #(String, Bool) {
  #("HTTP " <> int.to_string(code), code >= 400)
}
