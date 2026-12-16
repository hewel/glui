import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import glui.{type Node}
import glui/anchor
import glui/color
import glui/date
import glui/effect
import glui/headless/dialog as h_dialog
import glui/headless/disclosure
import glui/headless/menu
import glui/headless/menubar as h_bar
import glui/headless/popover as h_popover
import glui/headless/ui
import glui/rows
import glui/style as s
import glui/subscription
import glui/time
import glui/validation
import glui_shadcn/badge
import glui_shadcn/button
import glui_shadcn/card
import glui_shadcn/color_picker
import glui_shadcn/combobox
import glui_shadcn/command
import glui_shadcn/context_menu
import glui_shadcn/date_picker
import glui_shadcn/dialog
import glui_shadcn/dropdown_menu
import glui_shadcn/field
import glui_shadcn/input
import glui_shadcn/layout as l
import glui_shadcn/menubar
import glui_shadcn/popover
import glui_shadcn/separator
import glui_shadcn/sheet
import glui_shadcn/switch
import glui_shadcn/time_picker
import glui_shadcn/tokens as t
import glui_shadcn/typography as text
import lui_theme
import studio/state.{
  type Control, type Model, type Msg, Accent, Calendar, Clock, Commands, Context,
  Drawer, Help, Menu, Owner, Palette, PreviewMenu, Reset, Review, Ui, Venue,
}

pub const window = #("发布工作室", 1080, 780)

pub fn init() -> #(Model, effect.Effect(Msg)) {
  let #(_, width, height) = window
  state.init(width, height)
}

pub fn update(model: Model, msg: Msg) -> #(Model, effect.Effect(Msg)) {
  state.update(model, msg)
}

pub fn subscriptions(_model: Model) -> subscription.Subscription(Msg) {
  let commands = state.open(Palette)
  subscription.batch([
    subscription.resize(state.Resize),
    subscription.key("Ctrl+k", commands),
    subscription.key("Meta+k", commands),
  ])
}

pub fn view(model: Model) -> Node(Msg) {
  let content =
    l.column([
      toolbar(model),
      l.column([
        l.column([
          text.heading(1, "发布工作室"),
          muted("安排展览发布，核对时间、负责人和现场议程。"),
        ])
          |> glui.style([s.gap(1)]),
        l.grid(2, [editor(model), preview(model)])
          |> glui.style([
            s.gap(5),
            s.items_start(),
            s.at_max_width(860, [s.grid(1)]),
          ]),
      ])
        |> glui.role("main")
        |> glui.style([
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
    |> glui.style([s.w_percent(100), s.h_percent(100)])
  let layers = case ui.top_layer(model.ui) {
    None | Some(Owner) | Some(Venue) | Some(Commands) -> []
    Some(Help) -> [guide(model)]
    Some(key) if key == Menu || key == PreviewMenu -> {
      let parts = menu_parts(model, key)
      [dropdown_menu.content(parts, dropdown_menu.entries(parts))]
    }
    Some(Context) -> [context(model)]
    Some(key) -> [modal(model, key)]
  }
  l.stack([content, ..layers])
  |> glui.style([
    s.w_percent(100),
    s.h_percent(100),
    t.bg(t.Background),
    t.text(t.Foreground),
  ])
  |> lui_theme.dark()
}

fn muted(value: String) -> Node(msg) {
  text.muted(value) |> glui.style([s.text_wrap()])
}

fn help_parts(model: Model) {
  let assert ui.PopoverConfig(config, _) = state.config(model, Help)
  ui.popover(model.ui, Help, config, Ui)
}

fn menu_parts(model: Model, key: Control) {
  let assert ui.MenuConfig(config, _) = state.config(model, key)
  ui.menu(model.ui, key, config, Ui)
}

fn toolbar(model: Model) -> Node(Msg) {
  let bar = h_bar.connect(model.bar, state.bar_config(), state.Bar)
  let triggers =
    list.map(state.menu_items, fn(item) { menubar.trigger(bar, item) })
  let guide =
    popover.trigger(
      help_parts(model),
      glui.button("使用指南")
        |> glui.style([
          s.h(8),
          s.px(3),
          t.text(t.Foreground),
          t.rounded(t.RadiusMd),
          s.hover([t.bg(t.Accent)]),
          t.focus_visible(),
        ]),
    )
  l.row([
    guide,
    menubar.bar(bar, triggers),
    button.ghost("命令", state.open(Palette)) |> glui.id("studio-palette-trigger"),
    button.ghost("发布摘要", state.open(Drawer)) |> glui.id("studio-drawer-trigger"),
  ])
  |> glui.role("toolbar")
  |> glui.label("发布工作室操作")
  |> glui.style([
    s.h_px(52),
    s.items_center(),
    s.gap(2),
    s.px(4),
    t.bg(t.Card),
    s.border_bottom_token(1, "border_subtle"),
    s.scroll(),
  ])
}

fn guide(model: Model) -> Node(Msg) {
  let close = Ui(ui.Popover(Help, h_popover.Close(disclosure.Trigger)))
  popover.content_with(
    help_parts(model),
    [
      header("使用指南", "studio-help-close", close),
      muted("先选择负责人和发布时间，再核对并应用计划。本次会话会保留已应用的摘要。"),
      separator.separator(),
      muted("Ctrl+K 或 ⌘K 查找命令；Esc 关闭当前浮层。"),
    ],
    popover.Styles([s.w_px(320), s.max_w_percent(100)]),
  )
  |> glui.label("使用指南")
}

fn header(title: String, id: String, close: Msg) {
  l.row([
    text.heading(3, title),
    l.spacer(),
    button.icon_button(id, "close", "关闭 " <> title, button.Ghost, False, close),
  ])
  |> glui.style([s.items_center()])
}

fn edit(
  id: String,
  label: String,
  value: String,
  placeholder: String,
  change: fn(String) -> Msg,
  submit: Msg,
  error: Option(String),
) {
  input.input_with(
    input.Config(
      ..input.config(id, label, value, change),
      placeholder:,
      invalid: error != None,
      on_submit: Some(submit),
    ),
    input.styles(),
  )
}

fn lookup(
  model: Model,
  key: Control,
  label: String,
  hint: String,
  placeholder: String,
  empty: String,
  issues: List(validation.Issue),
) {
  let assert ui.ComboboxConfig(config, _) = state.config(model, key)
  let parts = ui.combobox(model.ui, key, config, Ui)
  let id = config.id <> "-input"
  field.field(
    id,
    label,
    Some(hint),
    validation.error_for(issues, id),
    key == Owner,
    combobox.combobox(parts, placeholder, empty),
  )
}

fn editor(model: Model) -> Node(Msg) {
  let draft = model.draft
  let issues = case model.attempted {
    True -> state.issues(draft)
    False -> []
  }
  let title_error = validation.error_for(issues, "studio-title")
  let title =
    field.field(
      "studio-title",
      "计划名称",
      None,
      title_error,
      True,
      edit(
        "studio-title",
        "计划名称",
        draft.title,
        "例如：春季展览发布",
        state.Title,
        state.Apply,
        title_error,
      ),
    )
  let owner =
    lookup(model, Owner, "负责人", "从策展团队中选择。", "搜索姓名", "没有匹配的负责人", issues)
  let venue =
    lookup(
      model,
      Venue,
      "地点",
      "可直接填写其他地点。",
      "搜索或填写地点",
      "没有匹配地点，可使用当前文字。",
      issues,
    )
  let remote = case draft.remote {
    True -> {
      let error = validation.error_for(issues, "studio-remote-link")
      [
        field.field(
          "studio-remote-link",
          "会议链接",
          None,
          error,
          True,
          edit(
            "studio-remote-link",
            "会议链接",
            draft.link,
            "https://",
            state.Link,
            state.Apply,
            error,
          ),
        ),
      ]
    }
    False -> []
  }
  card.card([
    text.heading(2, "发布设置"),
    title,
    l.grid(2, [owner, venue])
      |> glui.style([s.gap(3), s.at_max_width(480, [s.grid(1)])]),
    l.grid(3, [
      picker("studio-date-trigger", "日期", date.to_string(draft.date), Calendar),
      picker("studio-clock-trigger", "时间", time.to_string(draft.time), Clock),
      picker(
        "studio-accent-trigger",
        "主题色",
        color.to_string(draft.color),
        Accent,
      ),
    ])
      |> glui.style([s.gap(2), s.at_max_width(460, [s.grid(1)])]),
    switch.switch(
      "studio-remote",
      "包含远程说明",
      draft.remote,
      False,
      state.ShowRemote,
    ),
    ..list.append(remote, [
      separator.separator(),
      agenda(draft, issues),
      l.row([
        button.button("核对并应用", state.Apply) |> glui.id("studio-review-trigger"),
        muted(model.status) |> glui.role("status"),
      ])
        |> glui.style([s.wrap(), s.items_center(), s.gap(2)]),
    ])
  ])
  |> glui.style([s.w_percent(100), s.min_w(0), s.gap(4)])
}

fn picker(id: String, label: String, value: String, key: Control) {
  field.field(
    id,
    label,
    None,
    None,
    False,
    button.outline(value, state.open(key))
      |> glui.id(id)
      |> glui.label(label <> "：" <> value)
      |> glui.has_popup(glui.DialogPopup)
      |> glui.style([s.px(1), s.truncate(), s.tabular_nums()]),
  )
}

fn agenda(draft: state.Draft, issues: List(validation.Issue)) -> Node(Msg) {
  let add =
    button.secondary("添加议程", state.AddAgenda) |> glui.id("studio-add-agenda")
  l.column([
    l.row([text.heading(3, "现场议程"), l.spacer(), add])
      |> glui.style([s.wrap(), s.items_center(), s.gap(2)]),
    case validation.error_for(issues, "studio-add-agenda") {
      Some(message) -> field.error("studio-add-agenda", message)
      None ->
        glui.keyed_list_by(
          rows.items(draft.agenda),
          fn(row) { state.agenda_id(row.key) },
          fn(row) { agenda_row(row, issues) },
        )
        |> glui.style([s.gap(2)])
    },
  ])
  |> glui.style([s.gap(2)])
}

fn agenda_row(
  row: rows.Row(String),
  issues: List(validation.Issue),
) -> Node(Msg) {
  let id = state.agenda_id(row.key)
  let error = validation.error_for(issues, id)
  let editor =
    edit(
      id,
      "议程内容",
      row.value,
      "例如：确认现场物料",
      state.EditAgenda(row.key, _),
      state.Apply,
      error,
    )
    |> glui.style([s.basis_px(0), s.grow(), s.min_w(0)])
  let remove =
    button.icon_button(
      id <> "-remove",
      "close",
      "移除议程：" <> row.value,
      button.Ghost,
      False,
      state.RemoveAgenda(row.key),
    )
  let detail = case error {
    Some(message) -> [field.error(id, message)]
    None -> []
  }
  l.column([l.row([editor, remove]) |> glui.style([s.gap(1)]), ..detail])
  |> glui.style([s.gap(1)])
}

fn preview(model: Model) -> Node(Msg) {
  let draft = model.draft
  let open = Ui(ui.Menu(Context, menu.Open))
  let options =
    button.secondary("预览选项", open)
    |> glui.id("studio-preview-actions")
    |> glui.listen_keys(["Shift+F10", "ContextMenu"], fn(_) { #(open, True) })
  let title = case string.trim(draft.title) {
    "" -> "未命名计划"
    title -> title
  }
  let panel =
    card.card([
      l.row([text.heading(2, "发布预览"), l.spacer(), options])
        |> glui.style([s.wrap(), s.items_center(), s.gap(2)]),
      l.column([
        l.box([])
          |> glui.style([
            s.w(12),
            s.h(1),
            s.rounded_px(2),
            s.bg(color.rgb(draft.color)),
          ]),
        text.heading(2, title) |> glui.style([s.text_wrap()]),
        text.small(state.schedule(draft)) |> glui.style([s.tabular_nums()]),
      ])
        |> glui.style([
          s.p(4),
          s.gap(2),
          t.rounded(t.RadiusMd),
          t.bg(t.Popover),
          s.shadow_sm(),
        ]),
      facts(draft),
      case draft.pinned {
        True -> badge.badge("已固定摘要") |> glui.style([s.start()])
        False -> muted("可右键打开预览操作，或在预览选项上按 Shift+F10。")
      },
      ..published_panel(model.published)
    ])
    |> glui.style([s.w_percent(100), s.min_w(0), s.gap(4)])
  context_menu.trigger(menu_parts(model, Context), panel)
  |> glui.tab_index(-1)
  |> glui.label("预览操作")
}

fn context(model: Model) {
  let parts = menu_parts(model, Context)
  let panel = context_menu.content(parts, dropdown_menu.entries(parts))
  case menu.anchor_point(parts) {
    None ->
      anchor.attach(
        panel,
        anchor.Id("studio-preview-actions"),
        anchor.placement(anchor.Bottom),
      )
    Some(#(x, y)) ->
      panel
      |> glui.style([
        s.w_px(230),
        s.max_w_percent(100),
        s.max_h(28),
        s.scroll(),
        s.left(int.clamp(x, 0, int.max(0, model.width - 230))),
        s.top(int.clamp(y, 0, int.max(0, model.height - 112))),
      ])
  }
}

fn facts(draft: state.Draft) -> Node(Msg) {
  let owner = option.unwrap(draft.owner, "未选择")
  let venue = case string.trim(draft.venue) {
    "" -> "尚未填写"
    venue -> venue
  }
  l.grid(2, [fact("负责人", owner), fact("地点", venue)])
  |> glui.style([s.items_start(), s.gap(2)])
}

fn fact(label: String, value: String) -> Node(msg) {
  l.column([muted(label), text.small(value) |> glui.style([s.text_wrap()])])
  |> glui.style([s.gap(1)])
}

fn published_panel(published: Option(state.Published)) -> List(Node(Msg)) {
  case published {
    None -> []
    Some(snapshot) -> [
      separator.separator(),
      text.small("当前已应用：" <> snapshot.title) |> glui.style([s.text_wrap()]),
      muted(
        snapshot.schedule <> " · " <> int.to_string(snapshot.entries) <> " 项议程",
      ),
    ]
  }
}

fn modal(model: Model, key: Control) -> Node(Msg) {
  let assert ui.DialogConfig(config, _) = state.config(model, key)
  let parts = ui.dialog(model.ui, key, config, Ui)
  let draft = model.draft
  let close = state.dismiss(key)
  let styles = dialog.Styles(..dialog.styles(), close_button: None)
  case key {
    Drawer ->
      sheet.content_with(
        parts,
        sheet.Right,
        [
          modal_title(parts, "发布摘要", "studio-drawer-close", close),
          text.heading(2, draft.title) |> glui.style([s.text_wrap()]),
          sheet.description(parts, state.schedule(draft)),
          facts(draft),
          separator.separator(),
          text.small("现场议程"),
          ..list.map(rows.items(draft.agenda), fn(row) { muted(row.value) })
        ],
        sheet.Styles(..sheet.styles(), close_button: None),
      )
    Palette -> {
      let assert ui.CommandConfig(commands) = state.config(model, Commands)
      command.command_dialog(
        parts,
        ui.command(model.ui, Commands, commands, Ui),
        "查找命令",
        "搜索操作",
        "没有找到匹配的命令",
      )
    }
    Calendar ->
      dialog.content(parts, [
        dialog.title(parts, "选择发布日期"),
        date_picker.inline(
          "studio-day",
          "发布日历",
          model.date_cursor,
          state.BrowseDate,
        ),
        button.button("使用此日期", state.AcceptDate) |> glui.id("studio-date-save"),
      ])
    Clock -> clock_dialog(model, parts)
    Accent -> color_dialog(model, parts)
    Review ->
      dialog.content_with(
        parts,
        [
          modal_title(parts, "应用发布计划", "studio-review-close", close),
          text.heading(2, draft.title) |> glui.style([s.text_wrap()]),
          dialog.description(parts, state.schedule(draft)),
          facts(draft),
          dialog_actions("studio-confirm", "确认应用", state.Confirm, close),
        ],
        styles,
      )
    Reset ->
      dialog.content_with(
        parts,
        [
          modal_title(parts, "恢复默认设置？", "studio-reset-close", close),
          dialog.description(parts, "此操作会清空草稿修改，不会替换已应用的计划。"),
          dialog_actions(
            "studio-confirm-reset",
            "恢复默认",
            state.ConfirmReset,
            close,
          ),
        ],
        styles,
      )
    _ -> panic as "Expected a studio dialog"
  }
}

fn modal_title(
  parts: h_dialog.Parts(Msg),
  title: String,
  id: String,
  close: Msg,
) {
  l.row([
    dialog.title(parts, title),
    l.spacer(),
    button.icon_button(id, "close", "关闭 " <> title, button.Ghost, False, close),
  ])
  |> glui.style([s.items_center()])
}

fn dialog_actions(id: String, title: String, confirm: Msg, close: Msg) {
  dialog.footer([
    button.secondary("返回草稿", close) |> glui.id(id <> "-cancel"),
    button.button(title, confirm) |> glui.id(id),
  ])
}

fn clock_field(
  id: String,
  label: String,
  value: String,
  max: Int,
  change: fn(String) -> Msg,
) {
  let error = case int.parse(value) {
    Ok(n) if n >= 0 && n <= max -> None
    _ -> Some("请输入 0–" <> int.to_string(max) <> "。")
  }
  field.field(
    id,
    label,
    None,
    error,
    True,
    edit(id, label, value, "00", change, state.AcceptClock, error),
  )
}

fn clock_dialog(model: Model, parts: h_dialog.Parts(Msg)) {
  let clock = model.clock
  // The stepper clamps values. Keep raw manual edits until they validate.
  let picker = case model.manual {
    True ->
      l.grid(2, [
        clock_field("studio-clock-hour", "小时", clock.hour, 23, fn(hour) {
          state.EditClock(time.Clock(..clock, hour:))
        }),
        clock_field("studio-clock-minute", "分钟", clock.minute, 59, fn(minute) {
          state.EditClock(time.Clock(..clock, minute:))
        }),
      ])
      |> glui.style([s.gap(3), s.items_start()])
    False -> {
      let assert Ok(value) = time.parse_clock(clock)
      let assert Ok(morning) = time.new(9, 30)
      let assert Ok(afternoon) = time.new(14, 0)
      let assert Ok(evening) = time.new(18, 30)
      time_picker.time_picker(
        "studio-presets",
        "发布时间",
        value,
        [morning, afternoon, evening],
        False,
        fn(value) { state.EditClock(time.clock(value)) },
      )
    }
  }
  dialog.content(parts, [
    dialog.title(parts, "选择发布时间"),
    switch.switch(
      "studio-clock-manual",
      "手动输入",
      model.manual,
      False,
      state.Manual,
    ),
    picker,
    button.button("使用此时间", state.AcceptClock) |> glui.id("studio-clock-save"),
  ])
}

fn color_dialog(model: Model, parts: h_dialog.Parts(Msg)) {
  let assert Ok(teal) = color.new(0x235c50)
  let assert Ok(blue) = color.new(0x355b87)
  let assert Ok(clay) = color.new(0x9e4e3c)
  let error = case color.parse(model.color) {
    Ok(_) -> None
    Error(_) -> Some("请输入 #RRGGBB 格式的颜色。")
  }
  let picker =
    color_picker.color_picker_text(
      "studio-color",
      "十六进制颜色",
      model.color,
      model.draft.color,
      [teal, blue, clay],
      False,
      state.EditColor,
      fn(value) { state.EditColor(color.to_string(value)) },
      color_picker.styles(),
    )
    |> glui.listen_keys(["Enter"], fn(_) { #(state.AcceptColor, True) })
  dialog.content(parts, [
    dialog.title(parts, "选择主题色"),
    field.field("studio-color-hex", "十六进制颜色", None, error, True, picker),
    button.button("使用此颜色", state.AcceptColor) |> glui.id("studio-color-save"),
  ])
}
