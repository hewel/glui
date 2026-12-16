//// A native HTTP client. Request drafts stay in memory and request errors never
//// print submitted URLs, header values or bodies.

import api/response
import gleam/int
import gleam/list
import gleam/option.{None, Some}
import gleam/result
import gleam/string
import glui
import glui/anchor
import glui/effect.{type Effect}
import glui/headless/collection
import glui/headless/select as method_select
import glui/style as s
import glui/subscription
import glui_shadcn/alert
import glui_shadcn/badge
import glui_shadcn/button
import glui_shadcn/card
import glui_shadcn/input
import glui_shadcn/label
import glui_shadcn/layout
import glui_shadcn/scroll_area
import glui_shadcn/select
import glui_shadcn/separator
import glui_shadcn/textarea
import glui_shadcn/typography
import lui_theme

/// Initial HTTP workbench window.
pub const window = #("HTTP 客户端", 1100, 740)

/// HTTP is the only native capability used by this window.
pub const permissions = ["network"]

const request_key = "api/request"

const request_timeout_ms = 10_000

/// The current request draft and response state.
pub opaque type Model {
  Model(
    method: String,
    picker: method_select.State,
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
  MethodEvent(method_select.Event)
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
    Model("GET", method_select.init(), "", [Header(0, "", "")], 1, "", 0, Ready),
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
    MethodEvent(event) -> {
      let #(picker, intent, fx) =
        method_select.update(model.picker, event, methods(model.method))
      let method = case intent {
        method_select.Selected(id) -> string.uppercase(id)
        _ -> model.method
      }
      #(
        Model(..model, method: method, picker: picker),
        effect.map(fx, MethodEvent),
      )
    }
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
        model.method,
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
  layout.column([
    layout.column([
      typography.heading(1, "HTTP 客户端"),
      muted("编辑并发送 HTTP 请求，在右侧检查状态和响应正文。"),
    ])
      |> glui.style([s.gap(3), s.stretch(), s.start()])
      |> glui.style([s.gap(1)]),
    layout.row([request_view(model), response_view(model.result)])
      |> glui.style([s.gap(3), s.items_center(), s.start()])
      |> glui.style([
        s.w_percent(100),
        s.stretch(),
        s.gap(5),
        s.at_max_width(770, [s.flex_column()]),
      ]),
  ])
  |> glui.style([s.gap(3), s.stretch(), s.start()])
  |> glui.listen("key_down", True, fn(key) {
    case key {
      "Ctrl+Enter" | "Meta+Enter" -> #(Send, True)
      "Escape" -> #(Cancel, active(model))
      _ -> #(Ignore, False)
    }
  })
  |> glui.style([
    s.p(6),
    s.gap(5),
    s.w_percent(100),
    s.h_percent(100),
    s.scroll(),
    s.bg_token("surface"),
    s.text_token("text"),
  ])
  |> lui_theme.dark()
}

fn request_view(model: Model) -> glui.Node(Msg) {
  card.card([
    typography.heading(2, "请求"),
    layout.row([
      layout.column([
        label.label("方法"),
        method_picker(model),
      ])
        |> glui.style([s.gap(3), s.stretch(), s.start()])
        |> glui.style([s.w(27), s.gap(1)]),
      layout.column([
        label.label("网址"),
        input.input_with(
          input.Config(
            ..input.config("url", "请求网址", model.url, SetUrl),
            placeholder: "https:// 或 http://",
            on_submit: Some(Send),
          ),
          input.styles(),
        )
          |> private_value,
      ])
        |> glui.style([s.gap(3), s.stretch(), s.start()])
        |> glui.style([s.basis_px(0), s.grow(), s.min_w(0), s.gap(1)]),
    ])
      |> glui.style([s.gap(3), s.items_center(), s.start()])
      |> glui.style([s.items_start()]),
    separator.separator(),
    layout.column([
      layout.row([
        label.label("请求标头"),
        button.secondary("添加标头", AddHeader)
          |> glui.id("add-header")
          |> glui.role("button")
          |> glui.label("添加标头")
          |> glui.tab_index(0)
          |> glui.disabled(list.length(model.headers) >= 12),
      ])
        |> glui.style([s.gap(3), s.items_center(), s.start()])
        |> glui.style([s.between(), s.wrap()]),
      glui.keyed_list(
        items: model.headers,
        key: fn(header) { header.id },
        render: header_view,
      )
        |> glui.style([s.gap(2), s.stretch()]),
      muted("标头值在编辑时遮盖，不写入磁盘。"),
    ])
      |> glui.style([s.gap(3), s.stretch(), s.start()])
      |> glui.style([s.gap(2)]),
    layout.column([
      label.label("请求正文"),
      textarea.textarea_with(
        textarea.Config(
          ..textarea.config("body", "请求正文", model.body, SetBody),
          placeholder: "可选。发送 JSON 时请添加 Content-Type: application/json",
          on_submit: Some(Ignore),
        ),
        textarea.styles(),
      )
        |> private_value
        |> glui.style([s.h(28), s.p(3)]),
    ])
      |> glui.style([s.gap(3), s.stretch(), s.start()])
      |> glui.style([s.gap(1)]),
    layout.row([
      button.button("发送请求", Send)
        |> glui.id("send")
        |> glui.role("button")
        |> glui.label("发送请求")
        |> glui.tab_index(0)
        |> glui.disabled(active(model)),
      button.secondary("取消", Cancel)
        |> glui.id("cancel")
        |> glui.role("button")
        |> glui.label("取消")
        |> glui.tab_index(0)
        |> glui.disabled(!active(model)),
      muted("Ctrl/⌘ + Enter"),
    ])
      |> glui.style([s.gap(3), s.items_center(), s.start()])
      |> glui.style([s.wrap()]),
  ])
  |> glui.style([s.p(5), s.gap(3)])
  |> glui.style(pane_style())
}

fn header_view(header: Header) -> glui.Node(Msg) {
  let id = header_id(header.id)
  layout.row([
    input.input_with(
      input.Config(
        ..input.config(id <> "-name", "标头名称", header.name, fn(name) {
          SetHeaderName(header.id, name)
        }),
        placeholder: "名称，例如 Accept",
        on_submit: Some(Ignore),
      ),
      input.styles(),
    )
      |> glui.style(field_style()),
    input.input_with(
      input.Config(
        ..input.config(id <> "-value", "标头值", header.value, fn(value) {
          SetHeaderValue(header.id, value)
        }),
        placeholder: "标头值",
        mode: input.Password,
        on_submit: Some(Ignore),
      ),
      input.styles(),
    )
      |> private_value
      |> glui.style(field_style()),
    button.ghost("移除", RemoveHeader(header.id))
      |> glui.id(id <> "-remove")
      |> glui.role("button")
      |> glui.label("移除")
      |> glui.tab_index(0),
  ])
  |> glui.style([s.gap(3), s.items_center(), s.start()])
  |> glui.style([s.gap(2), s.w_percent(100)])
}

fn header_id(id: Int) -> String {
  "header-" <> int.to_string(id)
}

fn private_value(node: glui.Node(msg)) -> glui.Node(msg) {
  glui.attr(node, "a11y_private", "true")
}

fn methods(method: String) -> method_select.Config {
  let items =
    list.map(
      ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"],
      fn(name) { collection.Item(string.lowercase(name), name, False) },
    )
  method_select.config(
    "method",
    collection.from_items(items),
    Some(string.lowercase(method)),
  )
}

fn method_picker(model: Model) -> glui.Node(Msg) {
  let config = methods(model.method)
  let parts = method_select.connect(model.picker, config, MethodEvent)
  let trigger =
    select.trigger(parts, "请选择")
    |> glui.id("method")
    |> glui.label("HTTP 方法")
    |> glui.attr("description", model.method)
  case method_select.mounted(parts) {
    False -> trigger
    True -> {
      let trigger = case method_select.highlighted(parts) {
        Some(id) -> glui.active_descendant(trigger, "method-" <> id)
        None -> trigger
      }
      let options =
        list.map(collection.items(config.items), fn(item) {
          // Keep the select's scroll target around each stable option ID.
          layout.column([
            select.item(parts, item)
            |> glui.id("method-" <> item.id)
            |> glui.label(item.label),
          ])
          |> glui.id(method_select.item_id(parts, item.id))
        })
      layout.column([
        trigger,
        select.content(parts, options)
          |> glui.labelled_by(["method"])
          |> glui.attr("layer_trigger", "method")
          |> anchor.attach(anchor.Id("method"), config.placement),
      ])
      |> glui.style([s.stretch()])
    }
  }
}

fn response_view(state: RequestState) -> glui.Node(Msg) {
  let children = case state {
    Ready -> [muted("发送请求后，这里会显示状态码和响应正文。")]
    Running(_, _) -> [
      badge.badge_with(badge.Default, "正在等待响应…", badge.styles())
      |> glui.role("status"),
    ]
    Cancelled -> [
      alert.simple(alert.Default, "已取消等待", "服务器可能已经收到请求。可修改请求并再次发送。"),
    ]
    Failed(title, help) -> [
      alert.simple(alert.Destructive, title, help),
    ]
    Finished(code, body) -> {
      let #(status, failure) = response.status(code)
      [
        layout.row([
          badge.badge_with(
            case failure {
              True -> badge.Destructive
              False -> badge.Success
            },
            status,
            badge.styles(),
          )
            |> glui.role("status"),
          badge.badge_with(badge.Secondary, body.kind, badge.styles()),
        ])
          |> glui.style([s.gap(3), s.items_center(), s.start()])
          |> glui.style([s.wrap()]),
        ..body_contents(body)
      ]
    }
  }
  card.card([typography.heading(2, "响应"), ..children])
  |> glui.style([s.p(5), s.gap(3)])
  |> glui.style(pane_style())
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
        scroll_area.scroll_area(
          "response-body",
          list.map(lines, fn(line) {
            typography.text(line)
            |> glui.attr("font", "monospace")
            |> glui.style([s.text_px(14), s.text_wrap()])
          }),
        )
        |> glui.role("region")
        |> glui.label("响应正文")
        |> glui.tab_index(0)
        |> glui.style([
          s.h_px(420),
          s.w_percent(100),
          s.focus_visible([s.ring_inset_token(2, "focus_ring")]),
          s.gap(0),
          s.p(3),
          s.bg(lui_theme.code_bg),
          s.border_px_token(1, "border_subtle"),
          s.rounded_px(8),
          s.corners_continuous(),
          s.at_max_width(770, [s.h(70)]),
        ]),
      ])
  }
}

fn muted(value: String) -> glui.Node(msg) {
  typography.text(value)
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
