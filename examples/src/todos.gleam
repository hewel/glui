import gleam/int
import gleam/list
import glui
import glui/effect.{type Effect}
import glui/style as s
import glui/subscription
import glui_shadcn/button
import glui_shadcn/layout
import glui_shadcn/theme
import glui_shadcn/tokens as t
import glui_shadcn/typography
import todos/controls
import todos/task_import
import todos/task_store.{type Task}
import todos/tasks.{
  type Model, type Msg, Add, All, ClearCompleted, Completed, Delete, Edit,
  Import, NewTask, Open, Retry, ReverseOrder, SetAll, Show, Toggle,
}

pub const window = #("My tasks", 560, 704)

pub fn init() -> #(Model, Effect(Msg)) {
  tasks.init()
}

pub fn update(model: Model, msg: Msg) -> #(Model, Effect(Msg)) {
  tasks.update(model, msg)
}

pub fn subscriptions(_model: Model) -> subscription.Subscription(Msg) {
  subscription.key("Ctrl+n", NewTask)
}

pub fn view(model: Model) -> glui.Node(Msg) {
  layout.column([
    layout.row([
      typography.heading(1, "My tasks") |> glui.style([s.text_px(28)]),
      typography.muted(summary(model.tasks)) |> glui.style([s.tabular_nums()]),
    ])
      |> glui.style([s.h(10), s.w_percent(100), s.between(), s.items_center()]),
    layout.row([
      // Keep the draft and add button static; input_with branches on editor mode.
      glui.input(
        model.draft,
        placeholder: "Type a task and press Enter",
        on_change: Edit,
        submit: Add,
      )
        |> glui.id("draft")
        |> glui.role("textbox")
        |> glui.label("New task")
        |> glui.disabled(tasks.locked(model.storage))
        |> glui.style([
          t.padding_x(t.Space3),
          t.padding_y(t.Space2),
          t.text(t.Foreground),
          t.bg(t.Card),
          t.rounded(t.RadiusMd),
          t.border(t.Input),
          s.hover([t.border(t.BorderStrong)]),
          t.focus_visible(),
          s.disabled([t.bg(t.Disabled), t.text(t.DisabledInk)]),
          s.align_left(),
          s.basis_px(0),
          s.grow(),
          s.min_w(0),
          s.h_px(40),
          s.text_px(15),
        ]),
      button.button("Add", Add)
        |> glui.id("add")
        |> glui.role("button")
        |> glui.label("Add")
        |> glui.disabled(tasks.locked(model.storage))
        |> glui.style([s.w(22), s.h_px(40), s.text_px(15), s.rounded_px(8)]),
    ])
      |> glui.style([s.gap(3), s.w_percent(100)]),
    layout.row([
      layout.row([
        filter_button("All", All, model.filter),
        filter_button("Open", Open, model.filter),
        filter_button("Completed", Completed, model.filter),
      ])
        |> glui.style([
          s.gap(1),
          s.wrap(),
          s.p(1),
          s.bg_token("sunken"),
          s.rounded_px(10),
          s.border_px_token(1, "border_subtle"),
        ]),
      layout.spacer(),
      controls.text_action(
        case model.newest_first {
          True -> "Newest first"
          False -> "Oldest first"
        },
        ReverseOrder,
        24,
      )
        |> glui.style([s.align_right()]),
    ])
      |> glui.disabled(tasks.locked(model.storage))
      |> glui.style([s.w_percent(100), s.gap(2), s.items_center()]),
    results(
      tasks.visible(model.tasks, model.filter, model.newest_first),
      model.filter,
      model.storage,
    ),
    actions(model.tasks),
    status(model.storage, model.importer, model.notice)
      |> glui.prevent_close(
        model.storage == tasks.Saving || model.storage == tasks.WriteFailed,
      ),
  ])
  |> glui.style([
    s.start(),
    s.gap(5),
    s.p(8),
    s.bg_token("surface"),
    s.text_token("text"),
    theme.light(),
    ..theme.apply_palette(theme.neutral_light())
  ])
}

fn filter_button(
  title: String,
  filter: tasks.Filter,
  selected: tasks.Filter,
) -> glui.Node(Msg) {
  controls.quiet(title, Show(filter), 24)
  |> glui.selected(filter == selected)
  |> glui.style([
    s.selected([s.bg_token("panel"), s.text_token("text"), s.weight(600)]),
  ])
}

fn summary(items: List(Task)) -> String {
  let #(done, total) = tasks.progress(items)
  int.to_string(done) <> " of " <> int.to_string(total) <> " complete"
}

fn results(
  items: List(Task),
  filter: tasks.Filter,
  storage: tasks.Storage,
) -> glui.Node(Msg) {
  case storage, list.is_empty(items) {
    tasks.Opening, _ -> glui.text("Loading tasks…")
    tasks.ReadFailed(reason), _ ->
      glui.text(reason)
      |> glui.role("alert")
      |> glui.style([s.text_px(14), s.text_token("danger")])
    _, True -> {
      let hint = case filter {
        All -> "Add your first task above."
        Open -> "All tasks complete."
        Completed -> "No completed tasks yet."
      }
      glui.text(hint)
      |> glui.style([
        s.w_percent(100),
        s.h(32),
        s.text_px(14),
        s.text_token("muted"),
      ])
    }
    _, False ->
      glui.keyed_list_by(
        items: items,
        key: fn(task) { int.to_string(task.id) },
        render: task_row,
      )
      |> glui.style([
        s.w_percent(100),
        s.gap(2),
        s.shrink(),
        s.scroll(),
        s.start(),
        s.min_h(14),
      ])
  }
}

fn task_row(task: Task) -> glui.Node(Msg) {
  let label = case task.done {
    True -> "Undo"
    False -> "Done"
  }
  let ink = case task.done {
    True -> "muted"
    False -> "text"
  }
  layout.row([
    button.outline(label, Toggle(task.id)) |> controls.compact(15),
    glui.text(task.title)
      |> glui.style([
        s.grow(),
        s.shrink(),
        s.start(),
        s.align_left(),
        s.text_px(15),
        s.text_token(ink),
      ]),
    controls.quiet("Delete", Delete(task.id), 16),
  ])
  |> glui.style([
    s.w_percent(100),
    s.p(2),
    s.gap(2),
    s.items_center(),
    s.bg_token("panel"),
    s.border_px_token(1, "border_subtle"),
    s.rounded_px(8),
    s.corners_continuous(),
  ])
}

fn actions(items: List(Task)) -> glui.Node(Msg) {
  case list.is_empty(items) {
    True -> layout.row([])
    False -> {
      let finished = list.all(items, fn(task) { task.done })
      layout.row([
        controls.text_action(
          case finished {
            True -> "Reopen all"
            False -> "Complete all"
          },
          SetAll(!finished),
          26,
        )
          |> glui.style([s.align_left()]),
        case list.any(items, fn(task) { task.done }) {
          True ->
            controls.text_action("Clear completed", ClearCompleted, 32)
            |> glui.style([s.align_right()])
          False -> glui.text("") |> glui.style([s.w(30)])
        },
      ])
      |> glui.style([s.w_percent(100), s.between()])
    }
  }
}

fn status(
  storage: tasks.Storage,
  importer: task_import.Model,
  notice: String,
) -> glui.Node(Msg) {
  case storage {
    tasks.ReadFailed(_) ->
      button.button("Reload", Retry) |> controls.compact(28)
    tasks.WriteFailed ->
      layout.row([
        glui.text("Could not save changes.") |> glui.role("alert"),
        controls.quiet("Discard", tasks.Discard, 24),
        button.button("Retry save", Retry) |> controls.compact(28),
      ])
      |> glui.style([s.w_percent(100), s.between()])
    tasks.Opening -> layout.row([])
    _ -> {
      let panel = glui.map(task_import.view(importer), Import)
      case importer {
        task_import.Closed ->
          layout.row([
            glui.text(case notice, storage {
              "", tasks.Saving -> "Saving…"
              "", _ -> "Autosaved on this device"
              _, _ -> notice
            })
              |> glui.style([
                s.text_token("muted"),
                s.text_px(13),
                s.align_left(),
              ]),
            panel,
          ])
          |> glui.style([
            s.w_percent(100),
            s.between(),
            s.items_center(),
            s.border_top_token(-1, "border_subtle"),
            s.padding(8, 0, 0, 0),
          ])
        _ -> panel
      }
    }
  }
}
