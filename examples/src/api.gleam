//// A native HTTP client. Request drafts stay in memory and request errors never
//// print submitted URLs, header values or bodies.

import api/response
import gleam/int
import gleam/list
import gleam/result
import gleam/string
import glui
import glui/components as c
import glui/effect.{type Effect}
import glui/i18n
import glui/style as s
import glui/subscription
import glui/theme

/// Initial HTTP workbench window.
pub const window = #("HTTP 客户端", 1100, 740)

/// HTTP is the only native capability used by this window.
pub const permissions = ["network"]

const request_key = "api/request"

const request_timeout_ms = 10_000

/// The current request draft and response state.
pub opaque type Model {
  Model(
    method: c.SelectState(String),
    url: String,
    headers: List(Header),
    next_header_id: Int,
    body: String,
    next_request_id: Int,
    result: RequestState,
  )
}

type Header {
  Header(id: Int, name: String, value: String)
}

type RequestState {
  Ready
  Running(id: Int, secrets: List(String))
  Cancelled
  Failed(title: String, help: String)
  Finished(status: Int, body: response.Body)
}

/// Internal request builder and transport events.
pub opaque type Msg {
  SetMethod(c.SelectState(String))
  SetUrl(String)
  AddHeader
  RemoveHeader(Int)
  SetHeaderName(Int, String)
  SetHeaderValue(Int, String)
  SetBody(String)
  Send
  Cancel
  Returned(Int, Result(effect.Response, effect.Error))
  Ignore
}

/// Opens a blank GET request without network traffic.
pub fn init() -> #(Model, Effect(Msg)) {
  #(
    Model(c.select_state("GET"), "", [Header(0, "", "")], 1, "", 0, Ready),
    effect.focus("url"),
  )
}

/// Cancels outstanding UI delivery when the window closes.
pub fn subscriptions(_model: Model) -> subscription.Subscription(Msg) {
  subscription.close(Cancel)
}

/// Updates the request draft or accepts a result for the current request only.
pub fn update(model: Model, msg: Msg) -> #(Model, Effect(Msg)) {
  case msg {
    SetMethod(method) -> unchanged(Model(..model, method: method))
    SetUrl(url) -> unchanged(Model(..model, url: url))
    SetBody(body) -> unchanged(Model(..model, body: body))
    SetHeaderName(id, value) ->
      change_header(model, id, fn(header) { Header(..header, name: value) })
    SetHeaderValue(id, value) ->
      change_header(model, id, fn(header) { Header(..header, value: value) })
    AddHeader ->
      case list.length(model.headers) < 12 {
        False -> unchanged(model)
        True -> {
          let id = model.next_header_id
          #(
            Model(
              ..model,
              headers: list.append(model.headers, [Header(id, "", "")]),
              next_header_id: id + 1,
            ),
            effect.focus(header_id(id) <> "-name"),
          )
        }
      }
    RemoveHeader(id) ->
      unchanged(
        Model(
          ..model,
          headers: list.filter(model.headers, fn(header) { header.id != id }),
        ),
      )
    Send -> send(model)
    Cancel ->
      case model.result {
        Running(_, _) -> #(
          Model(..model, result: Cancelled),
          effect.cancel(request_key),
        )
        _ -> unchanged(model)
      }
    Returned(id, result) ->
      case model.result {
        Running(current, secrets) if id == current ->
          unchanged(Model(..model, result: receive(result, secrets)))
        _ -> unchanged(model)
      }
    Ignore -> unchanged(model)
  }
}

fn unchanged(model: Model) -> #(Model, Effect(Msg)) {
  #(model, effect.none())
}

fn change_header(
  model: Model,
  id: Int,
  change: fn(Header) -> Header,
) -> #(Model, Effect(Msg)) {
  let headers =
    list.map(model.headers, fn(header) {
      case header.id == id {
        True -> change(header)
        False -> header
      }
    })
  unchanged(Model(..model, headers: headers))
}

fn send(model: Model) -> #(Model, Effect(Msg)) {
  case model.result {
    Running(_, _) -> unchanged(model)
    _ ->
      case request(model) {
        Error(failure) -> unchanged(Model(..model, result: failure))
        Ok(req) -> {
          let id = model.next_request_id
          #(
            Model(
              ..model,
              result: Running(id, request_secrets(req)),
              next_request_id: id + 1,
            ),
            effect.named(
              request_key,
              effect.http(req, fn(result) { Returned(id, result) }),
            ),
          )
        }
      }
  }
}

fn request(model: Model) -> Result(effect.Request, RequestState) {
  use url <- result.try(validate_url(model.url))
  use headers <- result.try(headers(model.headers, 1, []))
  case string.code_unit_size(model.body) > 131_072 {
    True -> Error(Failed("请求正文过大", "请将正文缩减至 128 KiB 以内后重试。"))
    False ->
      Ok(effect.Request(
        c.select_value(model.method),
        url,
        headers,
        model.body,
        request_timeout_ms,
      ))
  }
}

fn validate_url(input: String) -> Result(String, RequestState) {
  let url = string.trim(input)
  case string.split_once(url, "://") {
    Ok(#(scheme, rest)) if scheme == "http" || scheme == "https" -> {
      let host = rest |> before("/") |> before("?") |> before("#")
      case
        host == ""
        || string.contains(host, "@")
        || string.contains(url, "#")
        || string.code_unit_size(url) > 8192
      {
        True -> Error(Failed("网址不可用", "请填写完整网址；不要在网址中放置登录凭据或片段。"))
        False -> Ok(url)
      }
    }
    _ -> Error(Failed("网址不可用", "请输入以 http:// 或 https:// 开头的完整网址。"))
  }
}

fn before(text: String, separator: String) -> String {
  case string.split_once(text, separator) {
    Ok(#(first, _)) -> first
    Error(_) -> text
  }
}

fn headers(
  source: List(Header),
  line: Int,
  valid: List(#(String, String)),
) -> Result(List(#(String, String)), RequestState) {
  case source {
    [] -> Ok(list.reverse(valid))
    [header, ..rest] -> {
      let name = string.trim(header.name)
      let value = string.trim(header.value)
      let reserved = case string.lowercase(name) {
        "host"
        | "content-length"
        | "transfer-encoding"
        | "connection"
        | "proxy-authorization" -> True
        _ -> False
      }
      case name, value, reserved {
        "", "", _ -> headers(rest, line + 1, valid)
        "", _, _ -> Error(header_error(line, "请填写标头名称，或删除该行。"))
        _, _, True -> Error(header_error(line, "此标头由客户端管理，请删除该行。"))
        _, _, False ->
          case
            string.code_unit_size(name) > 128
            || string.code_unit_size(value) > 8192
            || string.contains(value, "\n")
            || string.contains(value, "\r")
          {
            True -> Error(header_error(line, "标头过长或包含换行。请检查名称和值。"))
            False -> headers(rest, line + 1, [#(name, value), ..valid])
          }
      }
    }
  }
}

fn header_error(line: Int, help: String) -> RequestState {
  Failed("第 " <> int.to_string(line) <> " 个标头无效", help)
}

fn request_secrets(request: effect.Request) -> List(String) {
  let header_values =
    list.fold(request.headers, [], fn(found, header) {
      let name = string.lowercase(header.0)
      case name, header.1 {
        _, "" -> found
        "accept", _
        | "accept-language", _
        | "content-type", _
        | "user-agent", _
        -> found
        "authorization", value ->
          case string.split_once(value, " ") {
            Ok(#(_, token)) if token != "" -> [value, token, ..found]
            _ -> [value, ..found]
          }
        "cookie", value ->
          list.fold(string.split(value, ";"), [value, ..found], fn(found, pair) {
            case string.split_once(pair, "=") {
              Ok(#(_, value)) if value != "" -> [string.trim(value), ..found]
              _ -> found
            }
          })
        _, value -> [value, ..found]
      }
    })
  let query_values = case string.split_once(request.url, "?") {
    Error(_) -> []
    Ok(#(_, query)) ->
      query
      |> string.split("&")
      |> list.filter_map(fn(pair) {
        case string.split_once(pair, "=") {
          Ok(#(_, value)) if value != "" -> Ok(value)
          _ -> Error(Nil)
        }
      })
  }
  list.flatten([
    header_values,
    query_values,
    response.json_secrets(request.body),
  ])
}

fn receive(
  result: Result(effect.Response, effect.Error),
  secrets: List(String),
) -> RequestState {
  case result {
    Ok(res) -> {
      let declares_json =
        list.any(res.headers, fn(header) {
          string.lowercase(header.0) == "content-type"
          && string.contains(string.lowercase(header.1), "json")
        })
      Finished(res.status, response.format(res.body, declares_json, secrets))
    }
    // Raw native error strings may include URI or header values.
    Error(effect.Timeout) -> Failed("请求超时", "10 秒内未收到完整响应。请检查服务后重试。")
    Error(effect.PermissionDenied) -> Failed("网络权限被拒绝", "请检查应用的网络权限。")
    Error(effect.InvalidRequest(_)) -> Failed("无法发送此请求", "请检查网址和 HTTP 标头格式。")
    Error(effect.Network(_)) -> Failed("网络请求失败", "无法连接或读取响应。请检查地址、连接和证书后重试。")
    Error(_) -> Failed("请求未完成", "客户端无法完成请求，请重试。")
  }
}

fn active(model: Model) -> Bool {
  case model.result {
    Running(_, _) -> True
    _ -> False
  }
}

/// Renders the request builder and the latest response without exposing secrets
/// in labels, status messages, or accessibility values.
pub fn view(model: Model) -> glui.Node(Msg) {
  c.column([
    c.column([
      c.heading("HTTP 客户端", 1),
      muted("编辑并发送 HTTP 请求，在右侧检查状态和响应正文。"),
    ])
      |> glui.style([s.gap(1)]),
    c.row([request_view(model), response_view(model.result)])
      |> glui.style([
        s.w_percent(100),
        s.stretch(),
        s.gap(5),
        s.at_max_width(770, [s.flex_column()]),
      ]),
  ])
  |> glui.listen("key_down", True, fn(key) {
    case key {
      "Ctrl+Enter" | "Meta+Enter" -> #(Send, True)
      "Escape" -> #(Cancel, active(model))
      _ -> #(Ignore, False)
    }
  })
  |> glui.style([
    theme.light(),
    s.p(6),
    s.gap(5),
    s.w_percent(100),
    s.h_percent(100),
    s.scroll(),
    s.bg_token("surface"),
  ])
}

fn request_view(model: Model) -> glui.Node(Msg) {
  c.card([
    c.heading("请求", 2),
    c.row([
      c.column([
        c.label("方法"),
        c.select_localized(
          i18n.chinese(),
          "method",
          "HTTP 方法",
          methods(),
          model.method,
          False,
          SetMethod,
        ),
      ])
        |> glui.style([s.w(27), s.gap(1)]),
      c.column([
        c.label("网址"),
        c.input(
          "url",
          "请求网址",
          model.url,
          placeholder: "https:// 或 http://",
          disabled: False,
          invalid: False,
          change: SetUrl,
          submit: Send,
        )
          |> private_value,
      ])
        |> glui.style([s.basis_px(0), s.grow(), s.min_w(0), s.gap(1)]),
    ])
      |> glui.style([s.items_start()]),
    c.divider(),
    c.column([
      c.row([
        c.label("请求标头"),
        c.button(
          "add-header",
          "添加标头",
          c.Secondary,
          list.length(model.headers) >= 12,
          AddHeader,
        ),
      ])
        |> glui.style([s.between(), s.wrap()]),
      glui.keyed_list(
        items: model.headers,
        key: fn(header) { header.id },
        render: header_view,
      )
        |> glui.style([s.gap(2), s.stretch()]),
      muted("标头值在编辑时遮盖，不写入磁盘。"),
    ])
      |> glui.style([s.gap(2)]),
    c.column([
      c.label("请求正文"),
      c.textarea(
        "body",
        "请求正文",
        model.body,
        placeholder: "可选。发送 JSON 时请添加 Content-Type: application/json",
        disabled: False,
        invalid: False,
        change: SetBody,
        submit: Ignore,
      )
        |> private_value
        |> glui.style([s.h(28), s.p(3)]),
    ])
      |> glui.style([s.gap(1)]),
    c.row([
      c.button("send", "发送请求", c.Primary, active(model), Send),
      c.button("cancel", "取消", c.Secondary, !active(model), Cancel),
      muted("Ctrl/⌘ + Enter"),
    ])
      |> glui.style([s.wrap()]),
  ])
  |> glui.style(pane_style())
}

fn header_view(header: Header) -> glui.Node(Msg) {
  let id = header_id(header.id)
  c.row([
    c.input(
      id <> "-name",
      "标头名称",
      header.name,
      placeholder: "名称，例如 Accept",
      disabled: False,
      invalid: False,
      change: fn(name) { SetHeaderName(header.id, name) },
      submit: Ignore,
    )
      |> glui.style(field_style()),
    c.password_input(
      id <> "-value",
      "标头值",
      header.value,
      placeholder: "标头值",
      disabled: False,
      invalid: False,
      change: fn(value) { SetHeaderValue(header.id, value) },
      submit: Ignore,
    )
      |> private_value
      |> glui.style(field_style()),
    c.button(id <> "-remove", "移除", c.Quiet, False, RemoveHeader(header.id)),
  ])
  |> glui.style([s.gap(2), s.w_percent(100)])
}

fn header_id(id: Int) -> String {
  "header-" <> int.to_string(id)
}

fn private_value(node: glui.Node(msg)) -> glui.Node(msg) {
  glui.attr(node, "a11y_private", "true")
}

fn methods() -> List(c.Choice(String)) {
  list.map(
    ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"],
    fn(method) { c.Choice(string.lowercase(method), method, method, False) },
  )
}

fn response_view(state: RequestState) -> glui.Node(Msg) {
  let children = case state {
    Ready -> [muted("发送请求后，这里会显示状态码和响应正文。")]
    Running(_, _) -> [c.badge("正在等待响应…", c.Info) |> glui.role("status")]
    Cancelled -> [
      c.alert_localized(
        i18n.chinese(),
        c.Neutral,
        "已取消等待",
        "服务器可能已经收到请求。可修改请求并再次发送。",
      ),
    ]
    Failed(title, help) -> [
      c.alert_localized(i18n.chinese(), c.Danger, title, help),
    ]
    Finished(code, body) -> {
      let #(status, failure) = response.status(code)
      [
        c.row([
          c.badge(status, case failure {
            True -> c.Danger
            False -> c.Success
          })
            |> glui.role("status"),
          c.badge(body.kind, c.Neutral),
        ])
          |> glui.style([s.wrap()]),
        ..body_contents(body)
      ]
    }
  }
  c.card([c.heading("响应", 2), ..children]) |> glui.style(pane_style())
}

fn body_contents(body: response.Body) -> List(glui.Node(Msg)) {
  let notes = case body.note {
    "" -> []
    note -> [muted(note)]
  }
  case body.lines {
    [] -> notes
    lines ->
      list.append(notes, [
        c.scroll_area(
          "响应正文",
          420,
          list.map(lines, fn(line) {
            c.text(line)
            |> glui.attr("font", "monospace")
            |> glui.style([s.text_px(14), s.text_wrap()])
          }),
        )
        |> glui.style([
          s.gap(0),
          s.p(3),
          s.bg_token("subtle"),
          s.rounded_px(8),
          s.at_max_width(770, [s.h(70)]),
        ]),
      ])
  }
}

fn muted(value: String) -> glui.Node(msg) {
  c.text(value)
  |> glui.style([s.text_px(13), s.text_token("muted"), s.text_wrap()])
}

fn pane_style() -> List(s.Style) {
  [
    s.min_w(0),
    s.at_min_width(771, [s.basis_px(0), s.grow()]),
    s.at_max_width(770, [s.w_percent(100)]),
  ]
}

fn field_style() -> List(s.Style) {
  [s.basis_px(0), s.grow(), s.min_w(0)]
}
