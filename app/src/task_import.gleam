import controls
import effect.{type Effect}
import gleam/int
import gleam/string
import lusx
import lusx/style as s
import task_store
import ui

pub type Model {
  Closed
  Editing(url: String, error: String)
  Fetching(url: String)
}

pub type Msg {
  Open
  Close
  Address(String)
  Fetch
  Received(Result(effect.Response, effect.Error))
}

pub fn update(model: Model, msg: Msg) -> #(Model, Effect(Msg), List(String)) {
  case msg {
    Open -> #(Editing("", ""), effect.focus("address"), [])
    Close -> #(Closed, effect.cancel("import"), [])
    Address(url) -> #(Editing(url, ""), effect.none(), [])
    Fetch ->
      case model {
        Editing(value, _) -> {
          let url = string.trim(value)
          case url {
            "" -> #(Editing(value, "请输入网址"), effect.none(), [])
            _ -> {
              let request =
                effect.Request(
                  "GET",
                  url,
                  [#("Accept", "application/json")],
                  "",
                  10_000,
                )
              #(
                Fetching(url),
                effect.named("import", effect.http(request, Received)),
                [],
              )
            }
          }
        }
        _ -> #(model, effect.none(), [])
      }
    Received(result) ->
      case model {
        Fetching(url) -> {
          let titles = case result {
            Error(_) -> Error("请求失败，请检查网址或网络后重试")
            Ok(response) ->
              case response.status {
                status if status >= 200 && status < 300 ->
                  task_store.import_titles(response.body)
                status -> Error("服务器返回 HTTP " <> int.to_string(status))
              }
          }
          case titles {
            Ok(items) -> #(Closed, effect.none(), items)
            Error(reason) -> #(Editing(url, reason), effect.none(), [])
          }
        }
        _ -> #(model, effect.none(), [])
      }
  }
}

pub fn view(model: Model) -> ui.Node(Msg) {
  case model {
    Closed -> controls.quiet("从网址导入", Open, 30) |> ui.id("import")
    Editing(url, error) ->
      ui.column([
        ui.row([
          ui.input(
            url,
            placeholder: "https://…/tasks.json",
            on_change: Address,
            submit: Fetch,
          )
            |> ui.id("address")
            |> ui.label("任务列表网址")
            |> ui.invalid(error != "")
            |> lusx.inline([
              s.w(81),
              s.h(11),
              s.p(3),
              s.start(),
              s.bg(0xffffff),
              s.rounded_px(10),
            ]),
          controls.action("导入", Fetch, 20, True),
          controls.quiet("取消", Close, 19),
        ])
          |> lusx.inline([s.gap(2)]),
        case error {
          "" ->
            ui.text("导入 JSON 字符串数组，保留现有任务。")
            |> lusx.inline([s.text_color(0x52655e), s.text_px(14)])
          _ ->
            ui.text(error)
            |> ui.role("alert")
            |> lusx.inline([s.text_color(0x9a302c), s.text_px(14)])
        },
      ])
      |> lusx.inline([s.start(), s.gap(2)])
    Fetching(_) ->
      ui.row([
        ui.text("正在获取任务…") |> lusx.inline([s.start(), s.w(104)]),
        controls.quiet("取消", Close, 20),
      ])
  }
}
