import gallery/forms.{muted}
import gallery/state.{
  type Draft, type Model, type Msg, type Snapshot, CancelPreview, Done, Forms,
  History, Idle, Navigate, Plan, Reset, Running, Save, ShowTab, StartPreview,
  Zoom,
}
import gleam/int
import gleam/list
import glui
import glui/components as c
import glui/style as s
import lui_theme

pub fn view(model: Model) -> glui.Node(Msg) {
  c.column([
    c.tabs(
      "preview-tab",
      "工作台视图",
      [
        c.Choice("plan", Plan, "评审计划", False),
        c.Choice("history", History, "预览记录", False),
      ],
      model.tab,
      ShowTab,
    ),
    case model.tab {
      Plan -> plan(model)
      History -> history(model.history)
    }
      |> glui.attr("role", "tabpanel"),
  ])
  |> glui.style([s.gap(5)])
}

fn plan(model: Model) -> glui.Node(Msg) {
  c.grid(2, [settings(model), preview(model)])
  |> glui.style([s.gap(5), s.at_max_width(1072, [s.grid(1)])])
}

fn settings(model: Model) -> glui.Node(Msg) {
  let running = case model.job {
    Running(_, _) -> True
    _ -> False
  }
  let validation = case model.show_errors, state.snapshot(model.draft) {
    True, Error(error) -> [
      c.alert(c.Warning, "请检查评审设置", error),
    ]
    _, _ -> []
  }
  c.section(list.append(
    [
      c.column([c.heading("评审设置", 2), muted("修改设置时，右侧预览会同步更新。")])
        |> glui.style([s.gap(1)]),
      forms.name(model.draft, model.show_errors, StartPreview),
      forms.room(model.draft),
      c.divider(),
      forms.preferences(model.draft),
      c.button_group("预览操作", [
        c.button("preview-start", "生成预览", c.Primary, running, StartPreview),
        case running {
          True ->
            c.button(
              "preview-cancel",
              "取消生成",
              c.Secondary,
              False,
              CancelPreview,
            )
          False -> c.button("preview-reset", "恢复默认", c.Secondary, False, Reset)
        },
      ]),
      c.link("more-settings", "编辑参与者和议程", Navigate(Forms))
        |> glui.style([s.start()]),
    ],
    validation,
  ))
  |> glui.style([s.gap(4), s.rounded_px(8), s.corners_continuous()])
}

fn preview(model: Model) -> glui.Node(Msg) {
  let draft = model.draft
  let guests = case state.guest_count(draft) {
    Ok(count) -> int.to_string(count) <> " 人"
    Error(_) -> "人数未设置"
  }
  let progress = case model.job {
    Idle -> #("尚未生成预览", 0, -1)
    Running(_, phase) -> #("正在生成预览", { phase + 1 } * 11, phase)
    Done(_) -> #("预览已生成", 100, -1)
  }
  c.section([
    c.row([
      c.heading("实时预览", 2),
      c.spacer(),
      c.badge(state.format_name(draft.format), c.Info),
    ]),
    projection(draft),
    c.grid(2, [
      fact("会议地点", state.room_name(state.current_room(draft))),
      fact("参与人数", guests),
    ]),
    c.divider(),
    c.row([
      c.label("显示比例"),
      c.spacer(),
      c.badge(int.to_string(draft.zoom) <> "%", c.Neutral),
    ]),
    c.slider("preview-zoom", "显示比例", 50, 100, draft.zoom, 360, False, Zoom),
    c.row(case progress.2 < 0 {
      True -> [muted(progress.0)]
      False -> [c.spinner(progress.0, progress.2), muted(progress.0)]
    }),
    c.progress("预览生成进度", progress.1),
  ])
  |> glui.style([s.gap(3), s.rounded_px(8), s.corners_continuous()])
}

fn projection(draft: Draft) -> glui.Node(Msg) {
  let title = case state.missing_name(draft) {
    True -> "未命名评审"
    False -> draft.name
  }
  c.column([
    c.column([
      c.heading(title, 2)
        |> glui.style([
          s.text_px(12 + draft.zoom / 8),
          s.text_color(lui_theme.ink_dark_fg),
          s.truncate(),
          s.align_center(),
        ]),
      case draft.captions {
        True ->
          c.text("评审环境预览")
          |> glui.style([
            s.text_px(13),
            s.text_color(lui_theme.muted_dark),
            s.align_center(),
          ])
        False -> c.box([]) |> glui.style([s.h(4)])
      },
    ])
      |> glui.style([
        s.w_percent(draft.zoom),
        s.h(25),
        s.p(3),
        s.center(),
        s.gap(2),
        s.gradient_angle(
          0x27272a,
          lui_theme.subtle_dark,
          145,
        ),
        s.border(1, lui_theme.border_dark),
        s.shadow_rgba(0, 6, 16, -4, 0x09090b38),
        s.rounded_px(8),
        s.corners_continuous(),
      ]),
    case draft.reminder {
      True -> muted("提醒：请提前 5 分钟进入会议。")
      False -> c.box([])
    },
  ])
  |> glui.style([
    s.h(42),
    s.p(4),
    s.rounded_px(8),
    s.corners_continuous(),
    s.bg_token("sunken"),
    s.border_px_token(1, "border_subtle"),
    s.center(),
    s.items_center(),
    s.gap(2),
  ])
}

fn fact(title: String, value: String) -> glui.Node(msg) {
  c.column([muted(title), c.label(value)]) |> glui.style([s.gap(1)])
}

fn history(snapshots: List(Snapshot)) -> glui.Node(Msg) {
  case snapshots {
    [] ->
      c.panel([
        c.heading("还没有预览记录", 2),
        muted("在评审计划中生成预览，摘要会显示在这里。"),
        c.link("history-plan", "返回评审计划", ShowTab(Plan, "preview-tab-plan"))
          |> glui.style([s.start()]),
      ])
    _ ->
      c.column([
        c.heading("本次会话的预览", 2),
        muted("每条记录保留生成当时的设置。保存时会替换上次导出的摘要文件。"),
        c.column(list.index_map(snapshots, history_item)),
      ])
  }
}

fn history_item(snapshot: Snapshot, index: Int) -> glui.Node(Msg) {
  c.card([
    c.row([
      c.column([
        c.heading(snapshot.name, 3) |> glui.style([s.truncate()]),
        muted(
          state.format_name(snapshot.format)
          <> " · "
          <> state.room_name(snapshot.room)
          <> " · "
          <> int.to_string(snapshot.guests)
          <> " 人",
        ),
      ])
        |> glui.style([s.gap(1), s.grow(), s.min_w(0)]),
      c.button(
        "history-save-" <> int.to_string(index),
        "保存摘要",
        c.Secondary,
        False,
        Save(snapshot),
      ),
    ]),
  ])
  |> glui.style([s.p(4)])
}
