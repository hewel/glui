import todos/controls
import glui/effect.{type Effect}
import gleam/int
import gleam/list
import glui/style as s
import lui_theme
import glui/subscription
import todos/task_import
import todos/task_store.{type Task}
import todos/tasks.{
  type Model, type Msg, Add, All, ClearCompleted, Completed, Delete, Edit,
  Import, NewTask, Open, Retry, ReverseOrder, SetAll, Show, Toggle,
}
import glui
import glui/components as c

pub const window = #("我的待办", 560, 704)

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
  glui.column([
    glui.row([
      c.heading("我的待办", 1),
      c.muted(summary(model.tasks)) |> glui.style([s.tabular_nums()]),
    ])
      |> glui.style([s.h(10), s.w_percent(100), s.between(), s.items_center()]),
    glui.row([
      c.input(
        "draft",
        "新任务",
        model.draft,
        placeholder: "写下新任务，按回车添加",
        disabled: tasks.locked(model.storage),
        invalid: False,
        change: Edit,
        submit: Add,
      )
        |> glui.style([
          s.basis_px(0),
          s.grow(),
          s.min_w(0),
          s.h_px(40),
          s.text_px(15),
        ]),
      c.button("add", "添加", c.Primary, tasks.locked(model.storage), Add)
        |> glui.style([s.w(22), s.h_px(40), s.text_px(15), s.rounded_px(8)]),
    ])
      |> glui.style([s.gap(3), s.w_percent(100)]),
    c.row([
      c.row([
        filter_button("全部", All, model.filter),
        filter_button("待完成", Open, model.filter),
        filter_button("已完成", Completed, model.filter),
      ])
        |> c.segmented(),
      c.spacer(),
      controls.text_action(
        case model.newest_first {
          True -> "最新在前"
          False -> "最早在前"
        },
        ReverseOrder,
        20,
      )
        |> glui.style([s.align_right()]),
    ])
      |> glui.disabled(tasks.locked(model.storage))
      |> glui.style([s.w_percent(100), s.gap(2)]),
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
  ])
  |> lui_theme.light()
}

fn filter_button(
  title: String,
  filter: tasks.Filter,
  selected: tasks.Filter,
) -> glui.Node(Msg) {
  controls.quiet(title, Show(filter), 18) |> c.segment(filter == selected)
}

fn summary(items: List(Task)) -> String {
  let #(done, total) = tasks.progress(items)
  int.to_string(done) <> " / " <> int.to_string(total) <> " 已完成"
}

fn results(
  items: List(Task),
  filter: tasks.Filter,
  storage: tasks.Storage,
) -> glui.Node(Msg) {
  case storage, list.is_empty(items) {
    tasks.Opening, _ -> glui.text("正在读取本机任务…")
    tasks.ReadFailed(reason), _ ->
      glui.text(reason)
      |> glui.role("alert")
      |> glui.style([s.text_px(14), s.text_token("danger")])
    _, True -> {
      let hint = case filter {
        All -> "还没有任务，添加第一条吧"
        Open -> "全部完成了"
        Completed -> "还没有已完成的任务"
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
      glui.keyed_list(items: items, key: fn(task) { task.id }, render: task_row)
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
    True -> "撤销"
    False -> "完成"
  }
  let ink = case task.done {
    True -> "muted"
    False -> "text"
  }
  glui.row([
    controls.action(label, Toggle(task.id), 15, False),
    glui.text(task.title)
      |> glui.style([
        s.grow(),
        s.shrink(),
        s.start(),
        s.align_left(),
        s.text_px(15),
        s.text_token(ink),
      ]),
    controls.quiet("删除", Delete(task.id), 16),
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
    True -> glui.row([])
    False -> {
      let finished = list.all(items, fn(task) { task.done })
      glui.row([
        controls.text_action(
          case finished {
            True -> "全部撤销"
            False -> "全部完成"
          },
          SetAll(!finished),
          20,
        )
          |> glui.style([s.align_left()]),
        case list.any(items, fn(task) { task.done }) {
          True ->
            controls.text_action("清除已完成", ClearCompleted, 22)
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
    tasks.ReadFailed(_) -> controls.action("重新读取", Retry, 28, True)
    tasks.WriteFailed ->
      glui.row([
        glui.text("写入失败，尚未保存") |> glui.role("alert"),
        controls.quiet("放弃更改", tasks.Discard, 24),
        controls.action("重试保存", Retry, 28, True),
      ])
      |> glui.style([s.w_percent(100), s.between()])
    tasks.Opening -> glui.row([])
    _ -> {
      let panel = glui.map(task_import.view(importer), Import)
      case importer {
        task_import.Closed ->
          glui.row([
            glui.text(case notice, storage {
              "", tasks.Saving -> "正在保存…"
              "", _ -> "自动保存到本机"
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
