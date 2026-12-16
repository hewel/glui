import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import glui
import glui/effect
import glui/gestures as g
import glui/style as s
import glui/subscription
import glui_shadcn/badge
import glui_shadcn/button
import glui_shadcn/card
import glui_shadcn/label
import glui_shadcn/layout
import glui_shadcn/separator
import glui_shadcn/typography
import lui_theme

/// Title and initial size of the independent Kanban example.
pub const window = #("任务看板", 1180, 720)

type Stage {
  Backlog
  Active
  Done
}

type Direction {
  Earlier
  Later
  Backward
  Forward
}

type Card {
  Card(id: Int, title: String, description: String)
}

type Lane {
  Lane(stage: Stage, cards: List(Card))
}

type Target {
  Target(stage: Stage, before: Option(Int))
}

/// Board, selection, and transient manipulation state.
pub opaque type Model {
  Model(
    lanes: List(Lane),
    selected: Option(Int),
    refocus: Option(Int),
    dragging: Option(Int),
    over: Option(Target),
    notice: String,
    pane: g.Resize,
    width: Int,
  )
}

/// Events accepted by the Kanban board.
pub opaque type Msg {
  Select(Int)
  Move(Int, Direction)
  Drag(Int, g.DragEvent)
  Drop(Target, g.DropEvent)
  Divider(g.Resize)
  ResizeWindow(Int, Int)
  Reset
  Idle
}

fn starting_board() -> List(Lane) {
  [
    Lane(Backlog, [
      Card(1, "整理访谈摘要", "汇总访谈记录中的关键意见。"),
      Card(2, "核对页面文案", "统一提示、按钮与空状态的用词。"),
      Card(3, "准备发布清单", "列出发布前需要确认的事项。"),
    ]),
    Lane(Active, [
      Card(4, "校验交互原型", "走查原型里的主要操作路径。"),
      Card(5, "更新组件样式", "按评审结果修订组件库。"),
    ]),
    Lane(Done, [Card(6, "确认验收标准", "与团队确认本轮评审范围。")]),
  ]
}

/// Mount the board with local example tasks.
pub fn init() -> #(Model, effect.Effect(Msg)) {
  #(
    Model(starting_board(), None, None, None, None, "", g.resize(800), 1180),
    effect.none(),
  )
}

/// Keep layout and the splitter limits consistent with the window width.
pub fn subscriptions(_model: Model) -> subscription.Subscription(Msg) {
  subscription.resize(ResizeWindow)
}

/// Update selection, previews, and committed ordering.
pub fn update(model: Model, message: Msg) -> #(Model, effect.Effect(Msg)) {
  let model = case message {
    Idle -> model
    Reset ->
      Model(
        ..model,
        lanes: starting_board(),
        selected: None,
        refocus: None,
        dragging: None,
        over: None,
        notice: "已恢复初始看板。",
      )
    Select(id) -> Model(..model, selected: Some(id), refocus: None)
    Divider(pane) -> Model(..model, pane: pane)
    ResizeWindow(width, _) -> Model(..model, width: width)
    Move(id, direction) -> keyboard_move(model, id, direction)
    Drag(id, g.Began(_)) ->
      Model(
        ..model,
        selected: Some(id),
        refocus: None,
        dragging: Some(id),
        over: None,
        notice: "拖动中；按 Esc 取消。",
      )
    Drag(_, g.Moved(_)) -> model
    Drag(id, g.Ended(_)) ->
      case model.dragging == Some(id) {
        True -> Model(..model, dragging: None, over: None, notice: "未移动卡片。")
        False -> model
      }
    Drag(_, g.Cancelled(_)) ->
      Model(..model, dragging: None, over: None, notice: "已取消拖动。")
    Drop(target, g.DragEntered(source, _)) ->
      case model.dragging {
        Some(id) ->
          case card_id(id) == source {
            True -> Model(..model, over: Some(target))
            False -> model
          }
        None -> model
      }
    Drop(target, g.DragLeft(_, _)) ->
      case model.over == Some(target) {
        True -> Model(..model, over: None)
        False -> model
      }
    Drop(target, g.Dropped(source, _)) ->
      case model.dragging {
        Some(id) ->
          case card_id(id) == source {
            True -> place(model, id, target)
            False -> model
          }
        None -> model
      }
  }
  #(model, effect.none())
}

fn card_id(id: Int) -> String {
  "card-" <> int.to_string(id)
}

fn key(card: Card) -> Int {
  card.id
}

fn title(stage: Stage) -> String {
  case stage {
    Backlog -> "待处理"
    Active -> "进行中"
    Done -> "已完成"
  }
}

fn stage_id(stage: Stage) -> String {
  case stage {
    Backlog -> "backlog"
    Active -> "active"
    Done -> "done"
  }
}

fn tone(stage: Stage) -> badge.Variant {
  case stage {
    Backlog -> badge.Secondary
    Active -> badge.Default
    Done -> badge.Success
  }
}

fn locate(lanes: List(Lane), id: Int) -> Result(#(Lane, Card, Int), Nil) {
  list.find_map(lanes, fn(lane) {
    lane.cards
    |> list.index_map(fn(card, index) { #(card, index) })
    |> list.find_map(fn(pair) {
      let #(card, index) = pair
      case card.id == id {
        True -> Ok(#(lane, card, index))
        False -> Error(Nil)
      }
    })
  })
}

fn at(cards: List(Card), index: Int) -> Option(Int) {
  case list.drop(cards, index) {
    [card, ..] -> Some(card.id)
    [] -> None
  }
}

fn step(lane: Lane, index: Int, direction: Direction) -> Option(Target) {
  case lane.stage, direction {
    _, Earlier if index > 0 ->
      Some(Target(lane.stage, at(lane.cards, index - 1)))
    _, Later ->
      case at(lane.cards, index + 1) {
        Some(_) -> Some(Target(lane.stage, at(lane.cards, index + 2)))
        None -> None
      }
    Backlog, Forward | Done, Backward -> Some(Target(Active, None))
    Active, Backward -> Some(Target(Backlog, None))
    Active, Forward -> Some(Target(Done, None))
    _, _ -> None
  }
}

fn keyboard_move(model: Model, id: Int, direction: Direction) -> Model {
  case locate(model.lanes, id) {
    Ok(#(lane, _, index)) ->
      case step(lane, index, direction) {
        Some(target) -> place(model, id, target)
        None -> Model(..model, notice: "已经在该方向的边界。")
      }
    Error(_) -> model
  }
}

fn place(model: Model, id: Int, target: Target) -> Model {
  let change = case
    locate(model.lanes, id),
    list.find(model.lanes, fn(lane) { lane.stage == target.stage })
  {
    Ok(#(source, _, _)), Ok(destination) if source.stage == destination.stage ->
      case g.reorder(source.cards, key, id, target.before) {
        Ok(cards) -> Ok([Lane(source.stage, cards)])
        Error(_) -> Error(Nil)
      }
    Ok(#(source, _, _)), Ok(destination) ->
      case g.transfer(source.cards, destination.cards, key, id, target.before) {
        Ok(#(from, to)) ->
          Ok([Lane(source.stage, from), Lane(destination.stage, to)])
        Error(_) -> Error(Nil)
      }
    _, _ -> Error(Nil)
  }
  case change {
    Ok(changed) -> {
      let lanes =
        list.map(model.lanes, fn(lane) {
          case list.find(changed, fn(next) { next.stage == lane.stage }) {
            Ok(next) -> next
            Error(_) -> lane
          }
        })
      case locate(lanes, id) {
        Ok(#(lane, card, index)) ->
          Model(
            ..model,
            lanes: lanes,
            selected: Some(id),
            refocus: Some(id),
            dragging: None,
            over: None,
            notice: "已将「"
              <> card.title
              <> "」移至"
              <> title(lane.stage)
              <> "，第 "
              <> int.to_string(index + 1)
              <> " 项。",
          )
        Error(_) -> model
      }
    }
    Error(_) ->
      Model(..model, dragging: None, over: None, notice: "目标已不可用；卡片未移动。")
  }
}

/// Render the draggable board and a keyboard-operable detail pane.
pub fn view(model: Model) -> glui.Node(Msg) {
  let columns = list.map(model.lanes, fn(lane) { lane_view(model, lane) })
  let board = case model.width < 674 {
    True ->
      layout.column(columns) |> glui.style([s.gap(3), s.stretch(), s.start()])
    False -> glui.row(columns) |> glui.style([s.gap(3), s.stretch()])
  }
  let content = case model.width < 1000 {
    True ->
      layout.column([board, inspector(model)])
      |> glui.style([s.gap(3), s.stretch(), s.start()])
    False ->
      g.split_pane(
        "layout-splitter",
        "看板宽度",
        g.Horizontal,
        model.pane,
        g.Limits(610, model.width - 340),
        board,
        inspector(model),
        Divider,
      )
  }
  layout.column([
    layout.row([
      typography.heading(1, "任务看板"),
      button.secondary("恢复初始顺序", Reset)
        |> glui.id("reset-board")
        |> glui.role("button")
        |> glui.label("恢复初始顺序")
        |> glui.tab_index(0),
    ])
      |> glui.style([s.gap(3), s.items_center(), s.start()])
      |> glui.style([s.between(), s.wrap()]),
    secondary("拖动卡片到另一张卡片上方，或放到列末尾。"),
    content,
    separator.separator(),
    secondary(case model.notice {
      "" -> "通过 Tab 选中卡片；上下键改序，左右键换列。"
      notice -> notice
    })
      |> glui.role("status"),
  ])
  |> glui.style([s.gap(3), s.stretch(), s.start()])
  |> glui.role("main")
  |> glui.style([
    s.w_percent(100),
    s.h_percent(100),
    s.scroll(),
    s.p(8),
    s.gap(5),
    s.bg_token("surface"),
    s.text_token("text"),
    s.at_max_width(674, [s.p(4)]),
  ])
  |> lui_theme.dark()
}

fn lane_view(model: Model, lane: Lane) -> glui.Node(Msg) {
  let tail = Target(lane.stage, None)
  let append_text = case lane.cards {
    [] -> "将卡片移到此列"
    _ -> "放到列末尾"
  }
  let append =
    layout.row([secondary(append_text)])
    |> glui.style([s.gap(3), s.items_center(), s.start()])
    |> glui.id("append-" <> stage_id(lane.stage))
    |> g.drop_target(fn(event) { Drop(tail, event) })
    |> glui.style([
      s.center(),
      s.h(10),
      s.rounded_px(8),
      ..target_styles(model.over == Some(tail))
    ])
  layout.box([
    layout.row([
      typography.heading(3, title(lane.stage)),
      badge.badge_with(
        tone(lane.stage),
        int.to_string(list.length(lane.cards)),
        badge.styles(),
      ),
    ])
      |> glui.style([s.gap(3), s.items_center(), s.start()])
      |> glui.style([s.between()]),
    glui.keyed_list(items: lane.cards, key: key, render: fn(card) {
      card_view(model, lane.stage, card)
    })
      |> glui.style([s.gap(2), s.stretch()]),
    append,
  ])
  |> glui.style([
    s.gap(3),
    s.stretch(),
    s.start(),
    s.p(4),
    s.rounded_px(10),
    s.bg_token("subtle"),
    s.border_px_token(1, "border_subtle"),
  ])
  |> glui.role("group")
  |> glui.label(title(lane.stage))
  |> glui.style([
    s.gap(3),
    s.grow(),
    s.basis_px(0),
    s.min_w(0),
    s.rounded_px(10),
    s.corners_continuous(),
  ])
}

fn card_view(model: Model, stage: Stage, card: Card) -> glui.Node(Msg) {
  let target = Target(stage, Some(card.id))
  let selected = model.selected == Some(card.id)
  let moving = model.dragging == Some(card.id)
  let surface = case model.over == Some(target), moving, selected {
    True, _, _ -> target_styles(True)
    _, True, _ -> [s.bg_token("subtle"), s.border_px_token(1, "accent")]
    _, _, True -> [s.border_px_token(1, "accent")]
    _, _, _ -> target_styles(False)
  }
  layout.column([
    label.label(card.title) |> glui.style([s.text_wrap()]),
    secondary(card.description),
  ])
  |> glui.style([s.gap(3), s.stretch(), s.start()])
  |> glui.role("button")
  |> glui.label(card.title)
  |> glui.tab_index(0)
  |> glui.selected(selected)
  |> glui.focus(model.refocus == Some(card.id))
  |> glui.on("focus", fn(_) { Select(card.id) })
  |> glui.on("click", fn(_) { Select(card.id) })
  |> glui.listen("key_down", False, fn(chord) {
    case chord {
      "ArrowUp" -> #(Move(card.id, Earlier), True)
      "ArrowDown" -> #(Move(card.id, Later), True)
      "ArrowLeft" -> #(Move(card.id, Backward), True)
      "ArrowRight" -> #(Move(card.id, Forward), True)
      _ -> #(Idle, False)
    }
  })
  |> glui.attr("cursor", "grab")
  |> g.drag_source(card_id(card.id), fn(event) { Drag(card.id, event) })
  |> g.drop_target(fn(event) { Drop(target, event) })
  |> glui.style([
    s.p(3),
    s.min_h(16),
    s.gap(1),
    s.rounded_px(8),
    s.corners_continuous(),
    s.bg_token("panel"),
    s.hover([s.bg_token("hover")]),
    s.active([s.bg_token("subtle"), s.border_token("accent")]),
    s.focus_visible([s.ring_inset_token(2, "focus_ring")]),
    ..surface
  ])
}

fn target_styles(active: Bool) -> List(s.Style) {
  case active {
    True -> [s.bg_token("selected_surface"), s.border_px_token(1, "accent")]
    False -> [s.border_px_token(1, "border")]
  }
}

fn inspector(model: Model) -> glui.Node(Msg) {
  let detail = case model.selected {
    Some(id) -> locate(model.lanes, id)
    None -> Error(Nil)
  }
  let body = case detail {
    Error(_) -> [secondary("选中卡片后可查看详情，也可用按钮调整位置。")]
    Ok(#(lane, card, index)) -> [
      typography.heading(3, card.title),
      secondary(
        title(lane.stage) <> " · 第 " <> int.to_string(index + 1) <> " 项",
      ),
      secondary(card.description),
      button.button_group([
        move_button(lane, card.id, index, Earlier, "move-up", "上移"),
        move_button(lane, card.id, index, Later, "move-down", "下移"),
      ])
        |> glui.label("移到列中位置")
        |> glui.style([s.wrap(), s.gap(2)]),
      button.button_group([
        move_button(lane, card.id, index, Backward, "move-left", "移到上一列"),
        move_button(lane, card.id, index, Forward, "move-right", "移到下一列"),
      ])
        |> glui.label("移动到其他列")
        |> glui.style([s.wrap(), s.gap(2)]),
    ]
  }
  let info = case model.width >= 1000 {
    True -> [
      separator.separator(),
      secondary(
        "看板宽度 "
        <> int.to_string(int.clamp(g.size(model.pane), 610, model.width - 340))
        <> " px",
      ),
    ]
    False -> []
  }
  card.card([typography.heading(2, "卡片详情"), ..list.append(body, info)])
  |> glui.style([s.p(5), s.gap(3)])
  |> lui_theme.card_corners()
}

fn move_button(
  lane: Lane,
  id: Int,
  index: Int,
  direction: Direction,
  control: String,
  label: String,
) -> glui.Node(Msg) {
  button.secondary(label, Move(id, direction))
  |> glui.id(control)
  |> glui.role("button")
  |> glui.label(label)
  |> glui.tab_index(0)
  |> glui.disabled(step(lane, index, direction) == None)
}

fn secondary(text: String) -> glui.Node(msg) {
  typography.text(text)
  |> glui.style([s.text_px(14), s.text_wrap(), s.text_token("muted")])
}
