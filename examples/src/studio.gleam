import effect
import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import lusx
import lusx/style as s
import lusx/theme
import studio/state.{
  Accent, Calendar, Clock, Command, Context, Drawer, Help, Menu, Reset, Review,
}
import subscription
import ui
import ui/components as c
import ui/forms
import ui/forms/pickers as p
import ui/overlay as o

pub const window = #("发布工作室", 1080, 780)

/// Mount the release studio with a sample editable plan.
pub fn init() -> #(state.Model, effect.Effect(state.Msg)) {
  let #(_, width, height) = window
  state.init(o.Viewport(width, height))
}

/// Update the studio's working draft and layer focus.
pub fn update(
  model: state.Model,
  msg: state.Msg,
) -> #(state.Model, effect.Effect(state.Msg)) {
  state.update(model, msg)
}

/// Keep floating layers aligned to the viewport and make the command palette global.
pub fn subscriptions(
  _model: state.Model,
) -> subscription.Subscription(state.Msg) {
  let commands = state.Open(state.Command, "")
  subscription.batch([
    subscription.resize(state.Resize),
    subscription.key("Ctrl+k", commands),
    subscription.key("Meta+k", commands),
  ])
}

const toolbar_left = 16

const toolbar_gap = 8

const toolbar_height = 52

const help_width = 80

const ops_width = 80

const toolbar_button_height = 32

fn toolbar_anchor(x: Int, width: Int) -> o.Rect {
  o.Rect(
    x,
    { toolbar_height - toolbar_button_height } / 2,
    width,
    toolbar_button_height,
  )
}

/// Render the release studio and its top-level portal host.
pub fn view(model: state.Model) -> ui.Node(state.Msg) {
  let content =
    c.column([
      toolbar(),
      c.column([
        c.column([
          c.heading("发布工作室", 1),
          muted("安排展览发布，核对时间、负责人和现场议程。"),
        ])
          |> lusx.inline([s.gap(1)]),
        c.grid(2, [editor(model), preview(model)])
          |> lusx.inline([
            s.gap(5),
            s.items_start(),
            s.at_max_width(860, [s.grid(1)]),
          ]),
      ])
        |> ui.role("main")
        |> lusx.inline([
          s.basis_px(0),
          s.grow(),
          s.min_h(0),
          s.scroll(),
          s.px(6),
          s.py(5),
          s.gap(5),
          s.at_max_width(680, [s.px(3)]),
        ]),
    ])
    |> lusx.inline([s.w_percent(100), s.h_percent(100), s.gap(0)])
  let layers = case model.layer {
    None -> []
    Some(layer) -> [floating(model, layer.panel)]
  }
  o.portal(content, layers)
  |> lusx.inline([
    theme.light(),
    s.bg_token("surface"),
    s.text_token("text"),
  ])
}

fn toolbar() -> ui.Node(state.Msg) {
  c.row([
    toolbar_button("studio-guide", "使用指南", state.Help, help_width),
    toolbar_button("studio-ops", "计划操作", state.Menu, ops_width),
    toolbar_button("studio-commands", "命令", state.Command, 72),
    toolbar_button("studio-inspect", "发布摘要", state.Drawer, 80),
  ])
  |> ui.role("toolbar")
  |> ui.label("发布工作室操作")
  |> lusx.inline([
    s.h_px(toolbar_height),
    s.gap_x(toolbar_gap / 4),
    s.padding(0, toolbar_left, 0, toolbar_left),
    s.bg_token("panel"),
    s.border_bottom_token(1, "border_subtle"),
    s.scroll(),
  ])
}

fn toolbar_button(
  id: String,
  title: String,
  panel: state.Panel,
  width: Int,
) -> ui.Node(state.Msg) {
  c.compact_button(id, title, c.Quiet, False, state.Open(panel, id))
  |> lusx.inline([s.w_px(width), s.h_px(toolbar_button_height), s.px(1)])
}

fn muted(value: String) -> ui.Node(msg) {
  c.muted(value) |> lusx.inline([s.text_wrap()])
}

fn editor(model: state.Model) -> ui.Node(state.Msg) {
  let draft = model.draft
  let issues = case model.attempted {
    True -> state.issues(draft)
    False -> []
  }
  let title =
    forms.field(
      "计划名称",
      "",
      c.input(
        "studio-title",
        "计划名称",
        draft.title,
        placeholder: "例如：春季展览发布",
        invalid: False,
        disabled: False,
        change: state.Title,
        submit: state.Apply,
      ),
      forms.error_for(issues, "studio-title"),
    )
  let owner_error = forms.error_for(issues, "studio-owner")
  let owner =
    forms.field(
      "负责人",
      "从策展团队中选择。",
      forms.combo_box(
        "studio-owner",
        "负责人",
        "搜索姓名",
        "没有匹配的负责人",
        draft.owner_lookup,
        state.owners(),
        forms.LookupActions(
          state.OwnerLookup,
          state.OwnerPick,
          state.Apply,
          state.Ignore,
        ),
        invalid: owner_error != None,
      ),
      owner_error,
    )
  let venue =
    forms.field(
      "地点",
      "可直接填写其他地点。",
      forms.auto_complete(
        "studio-venue",
        "地点",
        "搜索或填写地点",
        "没有匹配地点，可使用当前文字。",
        draft.venue,
        state.venues(),
        forms.LookupActions(
          state.VenueLookup,
          state.VenuePick,
          state.VenueSubmit,
          state.Ignore,
        ),
        invalid: False,
      ),
      None,
    )
  let mode =
    c.switch("studio-remote", "包含远程说明", draft.remote, False, state.ShowRemote)
  let remote = case draft.remote {
    True -> [
      forms.field(
        "会议链接",
        "",
        c.input(
          "studio-remote-link",
          "会议链接",
          draft.link,
          placeholder: "https://",
          disabled: False,
          invalid: False,
          change: state.Link,
          submit: state.Apply,
        ),
        forms.error_for(issues, "studio-remote-link"),
      ),
    ]
    False -> []
  }
  c.section([
    c.heading("发布设置", 2),
    title,
    c.grid(2, [owner, venue])
      |> lusx.inline([s.at_max_width(480, [s.grid(1)])]),
    picker_triggers(draft),
    mode,
    ..list.append(remote, [
      c.divider(),
      agenda(draft, issues),
      footer(model.status),
    ])
  ])
  |> lusx.inline([s.w_percent(100), s.min_w(0), s.gap(4)])
}

fn picker_triggers(draft: state.Draft) -> ui.Node(state.Msg) {
  let date =
    picker_button("studio-date", "日期", p.date_text(draft.date), state.Calendar)
  let time =
    picker_button("studio-clock", "时间", p.time_text(draft.time), state.Clock)
  let color =
    picker_button(
      "studio-accent",
      "主题色",
      p.color_text(draft.color),
      state.Accent,
    )
  c.grid(3, [date, time, color])
  |> lusx.inline([s.gap(2), s.at_max_width(460, [s.grid(1)])])
}

fn picker_button(
  id: String,
  label: String,
  text: String,
  panel: state.Panel,
) -> ui.Node(state.Msg) {
  forms.field(
    label,
    "",
    c.button(id, text, c.Secondary, False, state.Open(panel, id))
      |> ui.label(label <> "：" <> text)
      |> lusx.inline([s.align_left(), s.truncate()]),
    None,
  )
}

fn agenda(draft: state.Draft, issues: List(forms.Issue)) -> ui.Node(state.Msg) {
  let add =
    c.compact_button(
      "studio-add-agenda",
      "添加议程",
      c.Secondary,
      False,
      state.Run(state.AddAgenda),
    )
  c.column([
    c.row([c.heading("现场议程", 3), c.spacer(), add])
      |> lusx.inline([s.wrap(), s.gap(2)]),
    case forms.error_for(issues, "studio-add-agenda") {
      Some(message) ->
        c.text(message)
        |> ui.role("status")
        |> lusx.inline([s.text_token("danger"), s.text_wrap()])
      None -> forms.repeat(draft.agenda, fn(row) { agenda_row(row, issues) })
    },
  ])
  |> lusx.inline([s.gap(2)])
}

fn agenda_row(
  row: forms.Row(String),
  issues: List(forms.Issue),
) -> ui.Node(state.Msg) {
  let id = state.agenda_id(row.key)
  let error = forms.error_for(issues, id)
  let input =
    c.input(
      id,
      "议程内容",
      row.value,
      placeholder: "例如：确认现场物料",
      disabled: False,
      invalid: error != None,
      change: fn(value) { state.EditAgenda(row.key, value) },
      submit: state.Apply,
    )
    |> lusx.inline([s.basis_px(0), s.grow(), s.min_w(0), s.h_px(34), s.py(1)])
  let remove =
    c.icon_button(
      id <> "-remove",
      "close",
      "移除议程：" <> row.value,
      False,
      state.RemoveAgenda(row.key),
    )
  let detail = case error {
    Some(message) -> [
      c.text(message)
      |> ui.role("status")
      |> lusx.inline([s.text_px(13), s.text_token("danger"), s.text_wrap()]),
    ]
    None -> []
  }
  c.column([c.row([input, remove]) |> lusx.inline([s.gap(1)]), ..detail])
  |> lusx.inline([s.gap(1)])
}

fn footer(status: String) -> ui.Node(state.Msg) {
  c.row([
    c.button("studio-apply", "核对并应用", c.Primary, False, state.Apply),
    muted(status) |> ui.role("status"),
  ])
  |> lusx.inline([s.wrap(), s.gap(2)])
}

fn preview(model: state.Model) -> ui.Node(state.Msg) {
  let draft = model.draft
  let context_id = "studio-preview-actions"
  let menu_button =
    c.compact_button(
      context_id,
      "预览选项",
      c.Secondary,
      False,
      state.Open(state.Context(model.viewport.width - 260, 184), context_id),
    )
  let title = case string.trim(draft.title) {
    "" -> "未命名计划"
    title -> title
  }
  let panel =
    c.section([
      c.row([c.heading("发布预览", 2), c.spacer(), menu_button])
        |> lusx.inline([s.wrap(), s.gap(2)]),
      c.panel([
        c.box([])
          |> lusx.inline([
            s.w(12),
            s.h(1),
            s.rounded_px(2),
            s.bg(p.rgb(draft.color)),
          ]),
        c.heading(title, 2) |> lusx.inline([s.text_wrap()]),
        c.label(state.schedule(draft)) |> lusx.inline([s.tabular_nums()]),
      ])
        |> lusx.inline([
          s.gap(2),
          s.bg_token("elevated"),
          s.shadow_md(),
          s.shadow_md_contact(),
        ]),
      facts(draft),
      case draft.pinned {
        True -> c.badge("已固定摘要", c.Info) |> lusx.inline([s.start()])
        False -> muted("可右键打开预览操作，或在预览选项上按 Shift+F10。")
      },
      ..published_panel(model.published)
    ])
    |> lusx.inline([s.w_percent(100), s.min_w(0), s.gap(4)])
  o.context_trigger(
    panel,
    fn(x, y) { state.Open(state.Context(x, y), context_id) },
    state.Ignore,
  )
}

fn facts(draft: state.Draft) -> ui.Node(state.Msg) {
  let owner = case draft.owner {
    Some(name) -> name
    None -> "未选择"
  }
  let venue = case string.trim(forms.lookup_text(draft.venue)) {
    "" -> "尚未填写"
    venue -> venue
  }
  c.grid(2, [fact("负责人", owner), fact("地点", venue)])
  |> lusx.inline([s.items_start()])
}

fn fact(label: String, value: String) -> ui.Node(msg) {
  c.column([muted(label), c.label(value) |> lusx.inline([s.text_wrap()])])
  |> lusx.inline([s.gap(1)])
}

fn published_panel(
  published: Option(state.Published),
) -> List(ui.Node(state.Msg)) {
  case published {
    None -> []
    Some(snapshot) -> [
      c.divider(),
      c.label("当前已应用：" <> snapshot.title) |> lusx.inline([s.text_wrap()]),
      muted(
        snapshot.schedule <> " · " <> int.to_string(snapshot.entries) <> " 项议程",
      ),
    ]
  }
}

fn floating(model: state.Model, panel: state.Panel) -> ui.Node(state.Msg) {
  let viewport = model.viewport
  let surface = state.surface(panel)
  let dismiss = o.Dismiss(state.Dismiss, Some(state.Dismiss), state.Ignore)
  case panel {
    Help ->
      o.popover(
        viewport,
        toolbar_anchor(toolbar_left, help_width),
        surface,
        dismiss,
        [
          muted("先选择负责人和发布时间，再核对并应用计划。本次会话会保留已应用的摘要。"),
          c.divider(),
          muted("Ctrl+K 或 ⌘K 查找命令；Esc 关闭当前浮层。"),
        ],
      )
    Menu ->
      o.dropdown_menu(
        viewport,
        toolbar_anchor(toolbar_left + help_width + toolbar_gap, ops_width),
        surface,
        dismiss,
        state.menu_actions(model.draft),
        state.Focus,
        state.Run,
      )
    Context(x, y) ->
      o.context_menu(
        viewport,
        x,
        y,
        surface,
        dismiss,
        state.context_actions(model.draft),
        state.Focus,
        state.Run,
      )
    Drawer ->
      o.drawer(viewport, surface, dismiss, [
        c.heading(model.draft.title, 2) |> lusx.inline([s.text_wrap()]),
        muted(state.schedule(model.draft)),
        facts(model.draft),
        c.divider(),
        c.label("现场议程"),
        ..list.map(forms.items(model.draft.agenda), fn(row) { muted(row.value) })
      ])
    Command ->
      o.command_palette(
        viewport,
        surface,
        dismiss,
        "搜索操作",
        "没有找到匹配的命令",
        model.query,
        state.commands(),
        forms.LookupActions(
          state.Search,
          fn(item) { state.Run(item.value) },
          state.Ignore,
          state.Ignore,
        ),
      )
    Calendar ->
      o.dialog(viewport, surface, dismiss, [
        p.date_picker(
          "studio-day",
          p.CalendarLabels("发布日历", "上月", "下月", [
            "一",
            "二",
            "三",
            "四",
            "五",
            "六",
            "日",
          ]),
          model.date_cursor,
          Some(model.draft.date),
          state.BrowseDate,
          state.SelectDate,
          state.Ignore,
        ),
      ])
    Clock ->
      o.dialog(viewport, surface, dismiss, [
        p.time_picker(
          "studio-clock",
          p.ClockLabels("小时", "分钟", "请输入 0–23。", "请输入 0–59。"),
          model.clock,
          times(),
          state.EditClock,
          state.AcceptClock,
        ),
        c.button(
          "studio-clock-save",
          "使用此时间",
          c.Primary,
          False,
          state.AcceptClock,
        )
          |> lusx.inline([s.start()]),
      ])
    Accent ->
      o.dialog(viewport, surface, dismiss, [
        p.color_picker(
          "studio-color-value",
          "十六进制颜色",
          "请输入 #RRGGBB 格式的颜色。",
          model.color,
          swatches(),
          state.EditColor,
          state.AcceptColor,
        ),
        c.button(
          "studio-color-save",
          "使用此颜色",
          c.Primary,
          False,
          state.AcceptColor,
        )
          |> lusx.inline([s.start()]),
      ])
    Review ->
      o.dialog(viewport, surface, o.Dismiss(state.Dismiss, None, state.Ignore), [
        c.heading(model.draft.title, 2) |> lusx.inline([s.text_wrap()]),
        muted(state.schedule(model.draft)),
        facts(model.draft),
        dialog_actions("studio-confirm", "确认应用", state.Confirm),
      ])
    Reset ->
      o.dialog(viewport, surface, o.Dismiss(state.Dismiss, None, state.Ignore), [
        muted("此操作会清空草稿修改，不会替换已应用的计划。"),
        dialog_actions("studio-confirm-reset", "恢复默认", state.ConfirmReset),
      ])
  }
}

fn dialog_actions(
  id: String,
  title: String,
  confirm: state.Msg,
) -> ui.Node(state.Msg) {
  c.button_group("确认操作", [
    c.button(id <> "-cancel", "返回草稿", c.Secondary, False, state.Dismiss),
    c.button(id, title, c.Primary, False, confirm),
  ])
  |> lusx.inline([s.end()])
}

fn times() -> List(c.Choice(p.Time)) {
  let assert Ok(morning) = p.time(9, 30)
  let assert Ok(afternoon) = p.time(14, 0)
  let assert Ok(evening) = p.time(18, 30)
  [
    c.Choice("morning", morning, "09:30", False),
    c.Choice("afternoon", afternoon, "14:00", False),
    c.Choice("evening", evening, "18:30", False),
  ]
}

fn swatches() -> List(c.Choice(p.Color)) {
  let assert Ok(teal) = p.color(0x235c50)
  let assert Ok(blue) = p.color(0x355b87)
  let assert Ok(clay) = p.color(0x9e4e3c)
  [
    c.Choice("teal", teal, "松绿", False),
    c.Choice("blue", blue, "海蓝", False),
    c.Choice("clay", clay, "陶红", False),
  ]
}
