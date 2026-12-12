import controls
import effect.{type Effect}
import gleam/int
import gleam/list
import lusx
import lusx/style as s
import subscription
import task_import
import task_store.{type Task}
import tasks.{
  type Model, type Msg, Add, All, ClearCompleted, Completed, Delete, Edit,
  Import, NewTask, Open, Retry, ReverseOrder, SetAll, Show, Toggle,
}
import ui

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

pub fn view(model: Model) -> ui.Node(Msg) {
  ui.column([
    ui.row([
      ui.text("我的待办") |> lusx.inline([s.start(), s.weight(600), s.text_px(30)]),
      ui.text(summary(model.tasks))
        |> lusx.inline([s.w(41), s.text_px(15), s.text_color(0x336354)]),
    ])
      |> lusx.inline([s.h(12), s.w_percent(100), s.between()]),
    ui.row([
      ui.input(
        model.draft,
        placeholder: "写下新任务，按回车添加",
        on_change: Edit,
        submit: Add,
      )
        |> ui.id("draft")
        |> ui.label("新任务")
        |> ui.disabled(tasks.locked(model.storage))
        |> lusx.inline([
          s.start(),
          s.grow(),
          s.shrink(),
          s.h(12),
          s.p(4),
          s.bg(0xffffff),
          s.rounded_px(12),
          s.text_px(17),
          s.text_color(0x203831),
        ]),
      ui.button("添加")
        |> ui.on_click(Add)
        |> ui.disabled(tasks.locked(model.storage))
        |> lusx.inline([
          s.w(22),
          s.h(12),
          s.bg(0x235c50),
          s.hover([s.bg(0x194b41)]),
          s.rounded_px(12),
          s.text_px(17),
          s.text_color(0xffffff),
        ]),
    ])
      |> lusx.inline([s.gap(3), s.w_percent(100)]),
    ui.row([
      controls.action("全部", Show(All), 17, model.filter == All),
      controls.action("待完成", Show(Open), 20, model.filter == Open),
      controls.action("已完成", Show(Completed), 20, model.filter == Completed),
      ui.text("") |> lusx.inline([s.grow()]),
      controls.quiet(
        case model.newest_first {
          True -> "最新在前"
          False -> "最早在前"
        },
        ReverseOrder,
        30,
      ),
    ])
      |> ui.disabled(tasks.locked(model.storage))
      |> lusx.inline([s.w_percent(100), s.gap(2)]),
    results(
      tasks.visible(model.tasks, model.filter, model.newest_first),
      model.filter,
      model.storage,
    ),
    actions(model.tasks),
    status(model.storage, model.importer, model.notice)
      |> ui.prevent_close(
        model.storage == tasks.Saving || model.storage == tasks.WriteFailed,
      ),
  ])
  |> lusx.inline([
    s.start(),
    s.gap(5),
    s.p(8),
    s.bg(0xf3f5f0),
    s.text_color(0x1c342e),
  ])
}

fn summary(items: List(Task)) -> String {
  let #(done, total) = tasks.progress(items)
  int.to_string(done) <> " / " <> int.to_string(total) <> " 已完成"
}

fn results(
  items: List(Task),
  filter: tasks.Filter,
  storage: tasks.Storage,
) -> ui.Node(Msg) {
  case storage, list.is_empty(items) {
    tasks.Opening, _ -> ui.text("正在读取本机任务…")
    tasks.ReadFailed(reason), _ ->
      ui.text(reason)
      |> ui.role("alert")
      |> lusx.inline([s.text_px(16), s.text_color(0x9a302c)])
    _, True -> {
      let hint = case filter {
        All -> "还没有任务，添加第一条吧"
        Open -> "全部完成了"
        Completed -> "还没有已完成的任务"
      }
      ui.text(hint)
      |> lusx.inline([
        s.w_percent(100),
        s.h(32),
        s.text_px(17),
        s.text_color(0x536861),
      ])
    }
    _, False ->
      ui.keyed_list(items: items, key: fn(task) { task.id }, render: task_row)
      |> lusx.inline([
        s.w_percent(100),
        s.gap(2),
        s.shrink(),
        s.scroll(),
        s.start(),
        s.min_h(14),
      ])
  }
}

fn task_row(task: Task) -> ui.Node(Msg) {
  let label = case task.done {
    True -> "撤销"
    False -> "完成"
  }
  let ink = case task.done {
    True -> 0x64716b
    False -> 0x1c342e
  }
  ui.row([
    controls.action(label, Toggle(task.id), 20, !task.done),
    ui.text(task.title)
      |> lusx.inline([
        s.grow(),
        s.shrink(),
        s.start(),
        s.text_px(17),
        s.text_color(ink),
      ]),
    controls.quiet("删除", Delete(task.id), 16),
  ])
  |> lusx.inline([
    s.w_percent(100),
    s.p(2),
    s.gap(2),
    s.bg(0xffffff),
    s.rounded_px(14),
  ])
}

fn actions(items: List(Task)) -> ui.Node(Msg) {
  case list.is_empty(items) {
    True -> ui.row([])
    False -> {
      let finished = list.all(items, fn(task) { task.done })
      ui.row([
        controls.quiet(
          case finished {
            True -> "全部撤销"
            False -> "全部完成"
          },
          SetAll(!finished),
          24,
        ),
        case list.any(items, fn(task) { task.done }) {
          True -> controls.quiet("清除已完成", ClearCompleted, 30)
          False -> ui.text("") |> lusx.inline([s.w(30)])
        },
      ])
      |> lusx.inline([s.w_percent(100), s.between()])
    }
  }
}

fn status(
  storage: tasks.Storage,
  importer: task_import.Model,
  notice: String,
) -> ui.Node(Msg) {
  case storage {
    tasks.ReadFailed(_) -> controls.action("重新读取", Retry, 28, True)
    tasks.WriteFailed ->
      ui.row([
        ui.text("写入失败，尚未保存") |> ui.role("alert"),
        controls.quiet("放弃更改", tasks.Discard, 24),
        controls.action("重试保存", Retry, 28, True),
      ])
      |> lusx.inline([s.w_percent(100), s.between()])
    tasks.Opening -> ui.row([])
    _ -> {
      let panel = ui.map(task_import.view(importer), Import)
      case importer {
        task_import.Closed ->
          ui.row([
            ui.text(case notice, storage {
              "", tasks.Saving -> "正在保存…"
              "", _ -> "自动保存到本机"
              _, _ -> notice
            })
              |> lusx.inline([s.text_color(0x52655e), s.text_px(14)]),
            panel,
          ])
          |> lusx.inline([s.w_percent(100), s.between()])
        _ -> panel
      }
    }
  }
}
