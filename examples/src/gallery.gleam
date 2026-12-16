import gallery/forms
import gallery/specimens
import gallery/state.{
  type Model, type Msg, type Page, DismissNotice, Feedback, Forms, Layout, Media,
  Navigate, Workbench,
}
import gallery/workbench
import gleam/option.{None, Some}
import glui
import glui/effect
import glui/style as s
import glui_shadcn/alert
import glui_shadcn/breadcrumb
import glui_shadcn/button
import glui_shadcn/layout.{column, row, stack}
import glui_shadcn/separator.{separator}
import glui_shadcn/sidebar
import glui_shadcn/typography.{heading, muted}
import lui_theme

pub const window = #("组件库 · 评审工作台", 1168, 792)

pub fn init() -> #(Model, effect.Effect(Msg)) {
  state.init()
}

pub fn update(model: Model, msg: Msg) -> #(Model, effect.Effect(Msg)) {
  state.update(model, msg)
}

pub fn view(model: Model) -> glui.Node(Msg) {
  let shell =
    row([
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
      alert.alert(notice.tone, [
        row([
          column([alert.title(notice.title), alert.description(notice.body)])
            |> glui.style([s.gap(1), s.grow(), s.min_w(0)]),
          button.icon_button(
            "dismiss-notice",
            "close",
            "关闭通知",
            button.Ghost,
            False,
            DismissNotice,
          ),
        ])
        |> glui.style([s.items_center(), s.gap(3)]),
      ])
        |> glui.label(notice.title)
        |> glui.style([
          s.w(96),
          s.max_w(96),
          s.margin(6),
          s.at_max_width(500, [s.w(80)]),
        ]),
    ]
  }
  stack(layers)
  |> glui.style([
    s.w_percent(100),
    s.h_percent(100),
    s.items_end(),
    s.clip(),
    s.bg_token("surface"),
    s.text_token("text"),
  ])
  |> lui_theme.light()
}

fn navigation(current: Page) -> glui.Node(Msg) {
  let item = fn(id, page) {
    sidebar.item(
      id,
      None,
      state.page_title(page),
      page == current,
      False,
      Navigate(page),
    )
  }
  sidebar.sidebar(
    "gallery-nav",
    "组件库页面",
    [heading(2, "组件库"), muted("桌面交互示例")],
    [
      item("nav-workbench", Workbench),
      item("nav-forms", Forms),
      item("nav-layout", Layout),
      item("nav-media", Media),
      item("nav-feedback", Feedback),
    ],
    [separator(), muted("本机工作区")],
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
    column([heading(1, title), muted(description)])
      |> glui.style([s.gap(2)]),
    content,
  ]
  column(case model.page {
    Workbench -> sections
    _ -> [
      breadcrumb.breadcrumb("面包屑导航", [
        breadcrumb.Link("breadcrumb-workbench", "评审工作台", Navigate(Workbench)),
        breadcrumb.Current(title),
      ]),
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
