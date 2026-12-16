import gleam/int
import glui
import glui/effect.{type Effect}
import glui/style as s
import glui_shadcn/button
import glui_shadcn/label
import glui_shadcn/layout
import glui_shadcn/separator
import glui_shadcn/typography
import lui_theme

pub const window = #("异常恢复", 580, 370)

pub const permissions: List(String) = []

pub type Model {
  Model(count: Int, outcome: String)
}

pub type Msg {
  Add
  Fail
  Write
  Written(Result(Nil, effect.Error))
}

pub fn init() -> #(Model, Effect(Msg)) {
  #(Model(0, "未执行写入"), effect.none())
}

pub fn update(model: Model, msg: Msg) -> #(Model, Effect(Msg)) {
  case msg {
    Add -> #(Model(..model, count: model.count + 1), effect.none())
    Fail -> panic as "recovery boundary"
    Write -> #(model, effect.write_file("forbidden.txt", "probe", Written))
    Written(Error(effect.PermissionDenied)) -> #(
      Model(..model, outcome: "已拒绝写入"),
      effect.none(),
    )
    Written(_) -> #(Model(..model, outcome: "权限状态异常"), effect.none())
  }
}

pub fn view(model: Model) -> glui.Node(Msg) {
  layout.column([
    layout.section([
      typography.heading(1, "异常恢复"),
      typography.text("已处理 " <> int.to_string(model.count) <> " 次更新")
        |> glui.attr("font", "monospace")
        |> glui.style([
          s.tabular_nums(),
          s.text_color(lui_theme.muted_dark),
        ]),
      layout.row([
        button.button("增加", Add)
          |> glui.id("add")
          |> glui.role("button")
          |> glui.label("增加")
          |> glui.tab_index(0),
        button.secondary("触发异常", Fail)
          |> glui.id("fail")
          |> glui.role("button")
          |> glui.label("触发异常")
          |> glui.tab_index(0),
      ])
        |> glui.style([s.gap(3), s.items_center(), s.start()])
        |> glui.style([s.gap(2)]),
      separator.separator(),
      layout.row([
        button.secondary("尝试写入", Write)
          |> glui.id("write")
          |> glui.role("button")
          |> glui.label("尝试写入")
          |> glui.tab_index(0),
        label.label(model.outcome),
      ])
        |> glui.style([s.gap(3), s.items_center(), s.start()])
        |> glui.style([s.gap(3), s.items_center()]),
    ])
    |> glui.style([
      s.gap(3),
      s.stretch(),
      s.start(),
      s.p(5),
      s.rounded_px(12),
      s.bg_token("panel"),
      s.border_px_token(1, "border_subtle"),
    ])
    |> glui.style([s.gap(4), s.rounded_px(8), s.corners_continuous()]),
  ])
  |> glui.style([s.gap(3), s.stretch(), s.start()])
  |> glui.style([
    s.w_percent(100),
    s.h_percent(100),
    s.p(6),
    s.center(),
    s.bg_token("surface"),
    s.text_token("text"),
  ])
  |> lui_theme.dark()
}
