import glui/effect.{type Effect}
import gleam/int
import glui/style as s
import lui_theme
import glui
import glui/components as c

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
  c.column([
    c.section([
      c.heading("异常恢复", 1),
      c.text("已处理 " <> int.to_string(model.count) <> " 次更新")
        |> glui.attr("font", "monospace")
        |> glui.style([
          s.tabular_nums(),
          s.text_color(lui_theme.muted_dark),
        ]),
      c.row([
        c.button("add", "增加", c.Primary, False, Add),
        c.button("fail", "触发异常", c.Secondary, False, Fail),
      ])
        |> glui.style([s.gap(2)]),
      c.divider(),
      c.row([
        c.button("write", "尝试写入", c.Secondary, False, Write),
        c.label(model.outcome),
      ])
        |> glui.style([s.gap(3), s.items_center()]),
    ])
      |> glui.style([s.gap(4), s.rounded_px(8), s.corners_continuous()]),
  ])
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
