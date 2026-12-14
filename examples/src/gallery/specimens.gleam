import gallery/forms.{muted}
import gallery/state.{
  type Model, type Msg, Copy, ExampleNotice, Navigate, Tooltip, Workbench,
}
import gleam/int
import gleam/list
import glui
import glui/components as c
import glui/i18n
import glui/style as s

pub fn layout() -> glui.Node(Msg) {
  c.grid(2, [
    c.card([
      c.heading("布局组合", 2),
      muted("行对齐操作，列组织内容，网格分配等宽区域。"),
      c.box([
        c.row([c.label("评审席位"), c.spacer(), c.badge("三组", c.Neutral)]),
        c.grid(3, [zone("主会场", "6 席"), zone("讨论区", "4 席"), zone("观察席", "2 席")]),
      ])
        |> glui.style([
          s.p(4),
          s.gap(3),
          s.bg_token("surface"),
          s.rounded_px(10),
        ]),
      c.divider(),
      c.heading("层叠与留白", 3),
      muted("提示标记独立于底层布局，叠放在右上角。"),
      c.stack([
        c.panel([c.heading("主会场", 3), muted("会议桌与投影区域")])
          |> glui.style([s.h(24), s.center(), s.gap(1)]),
        c.row([c.spacer(), c.badge("推荐", c.Success)])
          |> glui.style([
            s.absolute(),
            s.inset(10, 10, 10, 10),
            s.items_start(),
          ]),
      ]),
    ])
      |> glui.style([s.gap(4)]),
    c.card([
      c.heading("独立滚动区", 2),
      muted("滚动下方议程，或按 Tab 聚焦后用方向键浏览。"),
      c.scroll_area(
        "评审议程",
        244,
        list.index_map(
          [
            #("入场与签到", "确认参与者与设备状态"),
            #("目标确认", "明确本次需要做出的决定"),
            #("方案演示", "展示评审台的典型操作"),
            #("键盘走查", "验证焦点顺序与选中状态"),
            #("边界演示", "检查窄窗口、长内容和错误提示"),
            #("行动清单", "记录负责人及下一次同步时间"),
          ],
          agenda_line,
        ),
      )
        |> glui.style([
          s.p(3),
          s.gap(2),
          s.bg_token("surface"),
          s.rounded_px(10),
        ]),
      c.panel([
        c.label("边界提示"),
        muted("卡片划分独立内容；面板在同一内容区内归组。"),
      ])
        |> glui.style([s.gap(1)]),
    ])
      |> glui.style([s.gap(4)]),
  ])
  |> glui.style([s.gap(5), s.at_max_width(860, [s.grid(1)])])
}

fn zone(title: String, detail: String) -> glui.Node(msg) {
  c.column([c.label(title), muted(detail)])
  |> glui.style([s.p(2), s.gap(1), s.rounded_px(8), s.bg_token("panel")])
}

fn agenda_line(item: #(String, String), index: Int) -> glui.Node(msg) {
  c.row([
    c.badge(int.to_string(index + 1), c.Neutral) |> glui.style([s.w(6)]),
    c.column([c.label(item.0), muted(item.1)]) |> glui.style([s.gap(1)]),
  ])
  |> glui.style([s.p(3), s.bg_token("panel"), s.rounded_px(8)])
}

pub fn media() -> glui.Node(Msg) {
  c.grid(2, [
    c.card([
      c.heading("内容层级", 2),
      c.panel([
        c.heading("周五设计评审", 1),
        c.label("会议说明"),
        c.text("本次评审聚焦桌面端导航与输入体验。请先了解议程，并在讨论时记录实际遇到的问题。")
          |> glui.style([s.text_wrap()]),
      ]),
      c.divider(),
      c.row([
        c.avatar("林", "林舟"),
        c.column([c.label("林舟"), muted("评审主持人")]) |> glui.style([s.gap(1)]),
        c.spacer(),
        c.badge("已确认", c.Success),
      ]),
      c.link("media-workbench", "返回评审工作台", Navigate(Workbench))
        |> glui.style([s.start()]),
    ])
      |> glui.style([s.gap(4)]),
    c.card([
      c.heading("会场平面示意", 2),
      c.image(floor_plan, "由走廊连通的三个会议区，每区有两张桌子。")
        |> glui.style([s.clip()]),
      muted("示意图：三处讨论区由同一条走廊相连，入口位于下方。"),
      c.divider(),
      c.row([
        icon_label("info", "会场指引"),
        icon_label("check", "入口确认"),
        icon_label("warning", "勿占走廊"),
      ])
        |> glui.style([s.wrap(), s.gap(4)]),
    ])
      |> glui.style([s.gap(4)]),
  ])
  |> glui.style([s.gap(5), s.at_max_width(860, [s.grid(1)])])
}

fn icon_label(icon: String, description: String) -> glui.Node(msg) {
  c.row([
    c.icon(icon, description) |> glui.style([s.text_token("accent")]),
    muted(description),
  ])
  |> glui.style([s.gap(1)])
}

pub fn feedback(model: Model) -> glui.Node(Msg) {
  c.grid(2, [
    c.card([
      c.heading("就地反馈", 2),
      muted("关键信息留在操作附近，不打断当前工作。"),
      c.alert_localized(
        i18n.chinese(),
        c.Info,
        "预览只在本机生成",
        "安装包不包含网页运行时；这些交互在桌面窗口中运行。",
      ),
      c.alert_localized(
        i18n.chinese(),
        c.Warning,
        "远程评审需要访问口令",
        "切换评审方式后，请在输入与选择页填写至少 4 个字符。",
      ),
      c.alert_localized(
        i18n.chinese(),
        c.Success,
        "评审准备就绪",
        "当设置通过校验时，即可生成本地摘要。",
      ),
    ])
      |> glui.style([s.gap(4)]),
    c.card([
      c.heading("即时提示", 2),
      muted("悬停或聚焦可查看提示；按 Esc 收起。"),
      c.tooltip(
        c.button("feedback-copy", "复制评审摘要", c.Secondary, False, Copy),
        "复制到桌面剪贴板",
        model.tooltip,
        Tooltip,
      ),
      c.divider(),
      c.heading("短时通知", 3),
      muted("通知出现在窗口右下角，五秒后自动收起。"),
      c.button_group("通知演示", [
        c.button("feedback-notice", "发送测试通知", c.Primary, False, ExampleNotice),
        c.button("feedback-disabled", "不可用操作", c.Secondary, True, ExampleNotice),
      ]),
    ])
      |> glui.style([s.gap(4)]),
  ])
  |> glui.style([s.gap(5), s.at_max_width(860, [s.grid(1)])])
}

const floor_plan =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAlgAAAEEBAMAAAAG7Ff+AAAAHlBMVEX4+vbt8+3X5924y7+rva2ErJrDi0BHiXgoXlEcaVq76NvPAAAEuUlEQVR42u2dPXLiQBBGP3tlqQh9A2qv4AsQcAAnzhXhVBlnIFO6RMqd+AAOOMKeYIsjbEZJZn+CxWWL1YxaAhkJ3ldFIY2hS370tEfd7eHqVsiqaxAAC1jAAhawgAUCYAELWMA6a1hj8Vz/fMWNNNMQWMACFrCABQJgAevUCkpnUQKRkvLU7Vmw2lPknoYRdPaVOGHhWH7XCso/WHreN280v/c189p+qLH9+tze9rTG9nbls5ykrgCvHwd8CL89b/46UNtZ7MlnoWqNP8Jaw8OrNYtSVvCftoL36rHDy1h0aHuJZzENgQUsYCFgAQtYwAIWsFCj/iwk8lkin0XMAhawgIWABSxgAUsXUgr79n64cbfZjNI2NbO5qa3kY4udvWY2ez8sMuerwlj2mlmtZ40cx3tKHcey9vNEth4pc1dU6DjeU+w4bgcrlQXDSDamnk6xxNQiZe63i2XBEMrG1AZrJBOGVGruWpFMGBKpuWuFMmGIpQaudd3EsZwYRlIL10pkwRBJLVwrlgVDKDVxrV2AH68rfjTRi2F0Wtk6N/U21A3O9j8+nnzWRJrUjwaVf1GDmr+zQ7O9rpmGQeXC4r/RiaqurXp06LZZlLKCBxawgAUsBCxgAQtY5wFru3vUjK52j7KqR4du2+NZq8r37Y9uqy7NMTp025779+2LabTyVY7RgdumP0v0Z4n+LJYOwAIWsBCwgAUsYOnC+rMo3zfwrAnlezOsgPI9MYsAz/8binyWyGcRsxCwgAUsYFG+F+X7FeV7yveHle8RAR5YwAIW+SyRz4KHyGcRs4AFLFG+F+V7Ub6nfE/5ngAPLGABCwELWOSzRD5L5LOIWaJ8T/me8r0o3w95nWXbS3TjPdVBe6Dm3lOXMu/pmwrvaWNYGxuFVrvU5jYKrXbXLWwUMgtS+zS07X+8aeFY1n2b8xaOtfeLZyamxcG3OxsbhVY7a+c2Cq12BC9sFLIGjqXgSN+IvHns7huR80V334hcLLmRJusALGCRzxL5LJHPEvksYhawgAUsYCFgAQtYwAIWsBCwgEU+S+SzRD6LaYiABSxgAQtYwELAOrqubt+PI1sXWpGVz2dHvJz+2c5TPKvf0zAbqG1i1lFiVpFBpKQwrohZY7iIfJbIZ7EoBRawgIWABSxgAQtYwELAAhawzrk/K5p3d1U3D93ZDqb69HxWlKgzWjf36oxWMNGUfFafY1aiBrtdNNT97tGFJvJuNtx4E4w7Sfr1vfZIX+5srzsD20xDfVYpLEqsu6O0CvB66i7A1+1WpppSGOo0wOdpZ46l1+fOHEvbVQPHOlrMyhfdfYSvT93Z3r5wu8O9IbCABSwELP7fUJfbnxWL/izzLVlIzGrgWDGwrI4lhcBqELFiYFkdq5+uxTqrNaywR+uGuH9LmKC8y/jsZJe13P/Ewo/J3dPhSl2elfZqQdoL18qd0zBXX8J7b2JC6o5Zaa/CRNwzxyqVwk6q24r49BbH/vxU7+qG/dFcC7HOOqt8Vl+epT5eF9OQaQgsYAELWAhYwAIWsIAFLAQsYAGLfJbIZ4l8FtMQAQtYwAIWsICFgKWLaQzBs4AFLASsc81njclnMQ2BhYAFLGABa+j6C9VC4AdHzg4bAAAAAElFTkSuQmCC"
