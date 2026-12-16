import gleam/int
import gleam/option.{Some}
import gleam/string
import glui
import glui/effect.{type Effect}
import glui/style as s
import glui_shadcn/button
import glui_shadcn/input
import glui_shadcn/layout
import glui_shadcn/typography
import todos/controls
import todos/task_store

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

pub fn view(model: Model) -> glui.Node(Msg) {
  case model {
    Closed ->
      controls.text_action("从网址导入", Open, 22)
      |> glui.id("import")
      |> glui.style([s.align_right()])
    Editing(url, error) ->
      layout.column([
        layout.row([
          input.input_with(
            input.Config(
              ..input.config("address", "任务列表网址", url, Address),
              placeholder: "https://…/tasks.json",
              invalid: error != "",
              on_submit: Some(Fetch),
            ),
            input.styles(),
          )
            |> glui.style([s.w(81)]),
          button.button("导入", Fetch) |> controls.compact(20),
          controls.quiet("取消", Close, 19),
        ])
          |> glui.style([s.items_center(), s.gap(2)]),
        case error {
          "" -> typography.muted("导入 JSON 字符串数组，保留现有任务。")
          _ ->
            glui.text(error)
            |> glui.role("alert")
            |> glui.style([s.text_token("danger"), s.text_px(14)])
        },
      ])
      |> glui.style([s.start(), s.gap(2)])
    Fetching(_) ->
      layout.row([
        glui.text("正在获取任务…") |> glui.style([s.start(), s.w(104)]),
        controls.quiet("取消", Close, 20),
      ])
  }
}
