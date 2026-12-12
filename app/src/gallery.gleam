import effect
import gallery/forms.{muted}
import gallery/specimens
import gallery/state.{
  type Model, type Msg, type Page, DismissNotice, Feedback, Forms, Layout, Media,
  Navigate, Workbench,
}
import gallery/workbench
import gleam/option.{None, Some}
import lusx
import lusx/style as s
import lusx/theme
import ui
import ui/components as c

pub const window = #("组件库 · 评审工作台", 1168, 792)

pub fn init() -> #(Model, effect.Effect(Msg)) {
  state.init()
}

pub fn update(model: Model, msg: Msg) -> #(Model, effect.Effect(Msg)) {
  state.update(model, msg)
}

pub fn view(model: Model) -> ui.Node(Msg) {
  let shell =
    c.row([
      navigation(model.page),
      ui.keyed_list(
        items: [model],
        key: fn(item) { state.page_key(item.page) },
        render: page,
      )
        |> lusx.inline([
          s.h_percent(100),
          s.basis_px(0),
          s.grow(),
          s.min_w(0),
          s.stretch(),
        ]),
    ])
    |> lusx.inline([s.w_percent(100), s.h_percent(100), s.gap(0), s.stretch()])
  let layers = case model.notice {
    None -> [shell]
    Some(notice) -> [
      shell,
      c.toast(
        notice.tone,
        notice.title,
        notice.body,
        "dismiss-notice",
        DismissNotice,
      )
        |> lusx.inline([
          s.w(96),
          s.max_w(96),
          s.margin(6),
          s.at_max_width(500, [s.w(80)]),
        ]),
    ]
  }
  c.stack(layers)
  |> lusx.inline([
    s.w_percent(100),
    s.h_percent(100),
    s.items_end(),
    s.clip(),
    s.bg_token("surface"),
    s.text_token("text"),
    theme.light(),
    theme.token("accent", 0x235c50),
    theme.token("surface", 0xf3f5f0),
    theme.token("selection", 0xe1ede5),
    theme.token("border", 0xd3ded6),
    theme.token("muted", 0x50665d),
  ])
}

fn navigation(current: Page) -> ui.Node(Msg) {
  c.sidebar(
    "组件库页面",
    c.column([
      c.heading("组件库", 2),
      muted("桌面交互示例"),
    ])
      |> lusx.inline([s.px(2), s.py(2), s.gap(1)]),
    [
      #("nav-workbench", state.page_title(Workbench), Workbench),
      #("nav-forms", state.page_title(Forms), Forms),
      #("nav-layout", state.page_title(Layout), Layout),
      #("nav-media", state.page_title(Media), Media),
      #("nav-feedback", state.page_title(Feedback), Feedback),
    ],
    current,
    Navigate,
    c.column([c.divider(), muted("本机工作区")]) |> lusx.inline([s.px(2), s.gap(3)]),
  )
  |> lusx.inline([
    s.w(46),
    s.h_percent(100),
    s.at_max_width(760, [s.w(38), s.p(2)]),
  ])
}

fn page(model: Model) -> ui.Node(Msg) {
  let title = state.page_title(model.page)
  let breadcrumb = case model.page {
    Workbench -> c.breadcrumb([], title)
    _ ->
      c.breadcrumb(
        [#("breadcrumb-workbench", "评审工作台", Navigate(Workbench))],
        title,
      )
  }
  let #(description, content) = case model.page {
    Workbench -> #("设置评审环境、生成预览，并导出可分享的摘要。", workbench.view(model))
    Forms -> #("这些字段与工作台同步。试试方向键、切换评审方式，或提交不完整的设置。", forms.view(model))
    Layout -> #("对齐、分组与滚动各司其职，让内容在同一窗口中有清晰的层次。", specimens.layout())
    Media -> #("以一份评审邀请为例，查看正文、图标和图片如何各自传达信息。", specimens.media())
    Feedback -> #("在同一场景下比较常驻提示、按需说明和短时通知。", specimens.feedback(model))
  }
  c.column([
    breadcrumb,
    c.column([c.heading(title, 1), muted(description)])
      |> lusx.inline([s.gap(2)]),
    content,
  ])
  |> ui.attr("role", "main")
  |> lusx.inline([
    s.h_percent(100),
    s.w_percent(100),
    s.scroll(),
    s.px(8),
    s.py(5),
    s.gap(5),
    s.at_max_width(760, [s.px(4)]),
  ])
}
