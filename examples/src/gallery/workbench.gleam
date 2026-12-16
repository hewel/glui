import gallery/forms.{action, link}
import gallery/state.{
  type Draft, type Model, type Msg, type Snapshot, CancelPreview, Done, Forms,
  History, Idle, Navigate, Plan, Reset, Running, Save, ShowTab, StartPreview,
  Zoom,
}
import gleam/int
import gleam/list
import gleam/option.{Some}
import glui
import glui/canvas.{CubicTo, Point}
import glui/headless/collection
import glui/headless/slider as zoom
import glui/style as s
import glui_shadcn/alert
import glui_shadcn/badge
import glui_shadcn/button
import glui_shadcn/card.{card}
import glui_shadcn/label.{label}
import glui_shadcn/layout.{box, column, grid, row, spacer}
import glui_shadcn/progress
import glui_shadcn/separator.{separator}
import glui_shadcn/slider
import glui_shadcn/tabs
import glui_shadcn/typography.{heading, muted, text}
import lui_theme

pub fn view(model: Model) -> glui.Node(Msg) {
  let items = [
    collection.Item(state.tab_id(Plan), "评审计划", False),
    collection.Item(state.tab_id(History), "预览记录", False),
  ]
  let selected = state.tab_id(model.tab)
  let parts =
    tabs.connect(
      "preview",
      items,
      Some(selected),
      glui.Horizontal,
      False,
      True,
      fn(id) {
        case id {
          "history" -> ShowTab(History)
          _ -> ShowTab(Plan)
        }
      },
    )
  column([
    tabs.list(parts, list.map(items, tabs.trigger(parts, _)))
      |> glui.label("工作台视图"),
    tabs.panel(parts, selected, [
      case model.tab {
        Plan -> plan(model)
        History -> history(model.history)
      },
    ]),
  ])
  |> glui.style([s.gap(5)])
}

fn plan(model: Model) -> glui.Node(Msg) {
  grid(2, [settings(model), preview(model)])
  |> glui.style([s.gap(5), s.at_max_width(1072, [s.grid(1)])])
}

fn settings(model: Model) -> glui.Node(Msg) {
  let running = case model.job {
    Running(_, _) -> True
    _ -> False
  }
  let validation = case model.show_errors, state.snapshot(model.draft) {
    True, Error(error) -> [
      alert.simple(alert.Warning, "请检查评审设置", error),
    ]
    _, _ -> []
  }
  card(list.append(
    [
      column([heading(2, "评审设置"), muted("修改设置时，右侧预览会同步更新。")])
        |> glui.style([s.gap(1)]),
      forms.name(model.draft, model.show_errors, StartPreview),
      forms.room(model),
      separator(),
      forms.preferences(model.draft),
      button.button_group([
        action("preview-start", "生成预览", button.Default, running, StartPreview),
        case running {
          True ->
            action(
              "preview-cancel",
              "取消生成",
              button.Secondary,
              False,
              CancelPreview,
            )
          False ->
            action("preview-reset", "恢复默认", button.Secondary, False, Reset)
        },
      ])
        |> glui.label("预览操作"),
      link("more-settings", "编辑参与者和议程", Navigate(Forms)),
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
  card([
    row([
      heading(2, "实时预览"),
      spacer(),
      badge.badge(state.format_name(draft.format)),
    ]),
    projection(draft),
    grid(2, [
      fact("会议地点", state.room_name(draft.room)),
      fact("参与人数", guests),
    ]),
    separator(),
    row([
      label("显示比例"),
      spacer(),
      badge.badge_with(
        badge.Secondary,
        int.to_string(draft.zoom) <> "%",
        badge.styles(),
      ),
    ]),
    slider.slider(
      "preview-zoom",
      "显示比例",
      zoom.range(50, 100, 1),
      draft.zoom,
      360,
      False,
      Zoom,
    ),
    row(case progress.2 < 0 {
      True -> [muted(progress.0)]
      False -> [spinner(progress.0, progress.2), muted(progress.0)]
    })
      |> glui.style([s.gap(3), s.items_center()]),
    progress.progress(progress.1, 100, "预览生成进度"),
  ])
  |> glui.style([s.gap(3), s.rounded_px(8), s.corners_continuous()])
}

fn spinner(title: String, phase: Int) -> glui.Node(Msg) {
  let arc =
    canvas.path(Point(20.0, 11.0), [
      CubicTo(Point(20.0, 15.97), Point(15.97, 20.0), Point(11.0, 20.0)),
      CubicTo(Point(6.03, 20.0), Point(2.0, 15.97), Point(2.0, 11.0)),
      CubicTo(Point(2.0, 6.03), Point(6.03, 2.0), Point(11.0, 2.0)),
    ])
  row([])
  |> canvas.draw(canvas.Logical, [
    canvas.stroke(
      arc,
      canvas.StrokeStyle(2.5, canvas.RoundCap, canvas.RoundJoin),
      canvas.Solid(canvas.rgb(0x238d79)),
    ),
  ])
  |> glui.role("status")
  |> glui.label(title)
  |> glui.style([s.w_px(22), s.h_px(22), s.rotate(phase % 8 * 45)])
}

fn projection(draft: Draft) -> glui.Node(Msg) {
  let title = case state.missing_name(draft) {
    True -> "未命名评审"
    False -> draft.name
  }
  column([
    column([
      heading(2, title)
        |> glui.style([
          s.text_px(12 + draft.zoom / 8),
          s.text_color(lui_theme.ink_dark_fg),
          s.truncate(),
          s.align_center(),
        ]),
      case draft.captions {
        True ->
          text("评审环境预览")
          |> glui.style([
            s.text_px(13),
            s.text_color(lui_theme.muted_dark),
            s.align_center(),
          ])
        False -> box([]) |> glui.style([s.h(4)])
      },
    ])
      |> glui.style([
        s.w_percent(draft.zoom),
        s.h(25),
        s.p(3),
        s.center(),
        s.gap(2),
        s.gradient_angle(0x27272a, lui_theme.subtle_dark, 145),
        s.border(1, lui_theme.border_dark),
        s.shadow_rgba(0, 6, 16, -4, 0x09090b38),
        s.rounded_px(8),
        s.corners_continuous(),
      ]),
    case draft.reminder {
      True -> muted("提醒：请提前 5 分钟进入会议。")
      False -> box([])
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
  column([muted(title), label(value)]) |> glui.style([s.gap(1)])
}

fn history(snapshots: List(Snapshot)) -> glui.Node(Msg) {
  case snapshots {
    [] ->
      card([
        heading(2, "还没有预览记录"),
        muted("在评审计划中生成预览，摘要会显示在这里。"),
        link("history-plan", "返回评审计划", ShowTab(Plan)),
      ])
    _ ->
      column([
        heading(2, "本次会话的预览"),
        muted("每条记录保留生成当时的设置。保存时会替换上次导出的摘要文件。"),
        column(list.index_map(snapshots, history_item)),
      ])
  }
}

fn history_item(snapshot: Snapshot, index: Int) -> glui.Node(Msg) {
  card([
    row([
      column([
        heading(3, snapshot.name) |> glui.style([s.truncate()]),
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
      action(
        "history-save-" <> int.to_string(index),
        "保存摘要",
        button.Secondary,
        False,
        Save(snapshot),
      ),
    ]),
  ])
  |> glui.style([s.p(4)])
}
