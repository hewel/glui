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
import glui_shadcn/theme
import glui_shadcn/typography

/// Title and initial size of the independent Kanban example.
pub const window = #("Task board", 1180, 720)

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
      Card(
        1,
        "Summarize interviews",
        "Pull key themes from the interview notes.",
      ),
      Card(
        2,
        "Review UI copy",
        "Check that labels, hints and empty states use consistent terms.",
      ),
      Card(
        3,
        "Draft release checklist",
        "List the checks to run before launch.",
      ),
    ]),
    Lane(Active, [
      Card(4, "Test prototype", "Walk through the main user flows."),
      Card(
        5,
        "Update styles",
        "Apply review feedback to the component library.",
      ),
    ]),
    Lane(Done, [
      Card(
        6,
        "Agree on criteria",
        "Confirm what the team will review this round.",
      ),
    ]),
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
        notice: "Board reset.",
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
        notice: "Dragging a card. Press Esc to cancel.",
      )
    Drag(_, g.Moved(_)) -> model
    Drag(id, g.Ended(_)) ->
      case model.dragging == Some(id) {
        True ->
          Model(..model, dragging: None, over: None, notice: "Card not moved.")
        False -> model
      }
    Drag(_, g.Cancelled(_)) ->
      Model(..model, dragging: None, over: None, notice: "Drag canceled.")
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
    Backlog -> "Backlog"
    Active -> "In progress"
    Done -> "Done"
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
        None ->
          Model(..model, notice: "Cannot move any farther in that direction.")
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
            notice: "Moved “"
              <> card.title
              <> "” to "
              <> title(lane.stage)
              <> ", position "
              <> int.to_string(index + 1)
              <> ".",
          )
        Error(_) -> model
      }
    }
    Error(_) ->
      Model(
        ..model,
        dragging: None,
        over: None,
        notice: "Card not moved. The destination is no longer available.",
      )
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
        "Board width",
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
      typography.heading(1, "Task board"),
      button.secondary("Reset board", Reset)
        |> glui.id("reset-board")
        |> glui.role("button")
        |> glui.label("Reset board")
        |> glui.tab_index(0),
    ])
      |> glui.style([s.gap(3), s.items_center(), s.start()])
      |> glui.style([s.between(), s.wrap()]),
    secondary("Drop a card above another card or at the end of a column."),
    content,
    separator.separator(),
    secondary(case model.notice {
      "" ->
        "Tab to a card. Use Up and Down to reorder it, or Left and Right to change columns."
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
  |> glui.style([theme.dark(), ..theme.apply_palette(theme.neutral_dark())])
}

fn lane_view(model: Model, lane: Lane) -> glui.Node(Msg) {
  let tail = Target(lane.stage, None)
  let append_text = case lane.cards {
    [] -> "Drop a card here"
    _ -> "Drop at end"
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
    Error(_) -> [secondary("Select a card to see its details or move it.")]
    Ok(#(lane, card, index)) -> [
      typography.heading(3, card.title),
      secondary(title(lane.stage) <> " · Position " <> int.to_string(index + 1)),
      secondary(card.description),
      button.button_group([
        move_button(lane, card.id, index, Earlier, "move-up", "Move up"),
        move_button(lane, card.id, index, Later, "move-down", "Move down"),
      ])
        |> glui.label("Reorder card")
        |> glui.style([s.wrap(), s.gap(2)]),
      button.button_group([
        move_button(lane, card.id, index, Backward, "move-left", "Move left"),
        move_button(lane, card.id, index, Forward, "move-right", "Move right"),
      ])
        |> glui.label("Change columns")
        |> glui.style([s.wrap(), s.gap(2)]),
    ]
  }
  let info = case model.width >= 1000 {
    True -> [
      separator.separator(),
      secondary(
        "Board width "
        <> int.to_string(int.clamp(g.size(model.pane), 610, model.width - 340))
        <> " px",
      ),
    ]
    False -> []
  }
  card.card([typography.heading(2, "Card details"), ..list.append(body, info)])
  |> glui.style([s.p(5), s.gap(3), s.rounded_px(8), s.corners_continuous()])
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
