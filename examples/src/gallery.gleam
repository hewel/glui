import gallery/forms.{muted}
import gallery/specimens
import gallery/state.{
  type Model, type Msg, type Page, DismissNotice, Feedback, Forms, Layout, Media,
  Navigate, Workbench,
}
import gallery/workbench
import gleam/option.{None, Some}
import glui
import glui/components as c
import glui/effect
import glui/i18n
import glui/style as s
import glui/theme

pub const window = #("组件库 · 评审工作台", 1168, 792)

pub fn init() -> #(Model, effect.Effect(Msg)) {
  state.init()
}

pub fn update(model: Model, msg: Msg) -> #(Model, effect.Effect(Msg)) {
  state.update(model, msg)
}

pub fn view(model: Model) -> glui.Node(Msg) {
  let shell =
    c.row([
      navigation(model.page),
      glui.keyed_list(
        items: [model],
        key: fn(item) { state.page_key(item.page) },
        render: page,
      )
        |> glui.style([
          s.h_percent(100),
          s.basis_px(0),
          s.grow(),
          s.min_w(0),
          s.stretch(),
        ]),
    ])
    |> glui.style([s.w_percent(100), s.h_percent(100), s.gap(0), s.stretch()])
  let layers = case model.notice {
    None -> [shell]
    Some(notice) -> [
      shell,
      c.toast_localized(
        i18n.chinese(),
        notice.tone,
        notice.title,
        notice.body,
        "dismiss-notice",
        DismissNotice,
      )
        |> glui.style([
          s.w(96),
          s.max_w(96),
          s.margin(6),
          s.at_max_width(500, [s.w(80)]),
        ]),
    ]
  }
  c.stack(layers)
  |> glui.style([
    s.w_percent(100),
    s.h_percent(100),
    s.items_end(),
    s.clip(),
    s.bg_token("surface"),
    s.text_token("text"),
    theme.light(),
  ])
}

fn navigation(current: Page) -> glui.Node(Msg) {
  c.sidebar(
    "组件库页面",
    c.column([
      c.heading("组件库", 2),
      muted("桌面交互示例"),
    ])
      |> glui.style([s.px(2), s.py(2), s.gap(1)]),
    [
      #("nav-workbench", state.page_title(Workbench), Workbench),
      #("nav-forms", state.page_title(Forms), Forms),
      #("nav-layout", state.page_title(Layout), Layout),
      #("nav-media", state.page_title(Media), Media),
      #("nav-feedback", state.page_title(Feedback), Feedback),
    ],
    current,
    Navigate,
    c.column([c.divider(), muted("本机工作区")]) |> glui.style([s.px(2), s.gap(3)]),
  )
  |> glui.style([
    s.w(46),
    s.h_percent(100),
    s.at_max_width(760, [s.w(38), s.p(2)]),
  ])
}

fn page(model: Model) -> glui.Node(Msg) {
  let title = state.page_title(model.page)
  let #(description, content) = case model.page {
    Workbench -> #("设置评审环境、生成预览，并导出可分享的摘要。", workbench.view(model))
    Forms -> #("这些字段与工作台同步。试试方向键、切换评审方式，或提交不完整的设置。", forms.view(model))
    Layout -> #("对齐、分组与滚动各司其职，让内容在同一窗口中有清晰的层次。", specimens.layout())
    Media -> #("以一份评审邀请为例，查看正文、图标和图片如何各自传达信息。", specimens.media())
    Feedback -> #("在同一场景下比较常驻提示、按需说明和短时通知。", specimens.feedback(model))
  }
  let sections = [
    c.column([c.heading(title, 1), muted(description)])
      |> glui.style([s.gap(2)]),
    content,
  ]
  c.column(case model.page {
    Workbench -> sections
    _ -> [
      c.breadcrumb_localized(
        i18n.chinese(),
        [#("breadcrumb-workbench", "评审工作台", Navigate(Workbench))],
        title,
      ),
      ..sections
    ]
  })
  |> glui.attr("role", "main")
  |> glui.style([
    s.h_percent(100),
    s.w_percent(100),
    s.scroll(),
    s.px(8),
    s.py(5),
    s.gap(5),
    s.at_max_width(760, [s.px(4)]),
  ])
}
