import controls
import effect.{type Effect}
import gleam/int
import gleam/list
import lusx
import lusx/style as s
import lusx/theme
import subscription
import task_import
import task_store.{type Task}
import tasks.{
  type Model, type Msg, Add, All, ClearCompleted, Completed, Delete, Edit,
  Import, NewTask, Open, Retry, ReverseOrder, SetAll, Show, Toggle,
}
import ui
import ui/components as c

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
      c.heading("我的待办", 1),
      c.muted(summary(model.tasks)) |> lusx.inline([s.tabular_nums()]),
    ])
      |> lusx.inline([s.h(10), s.w_percent(100), s.between(), s.items_center()]),
    ui.row([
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
        |> lusx.inline([
          s.basis_px(0),
          s.grow(),
          s.min_w(0),
          s.h_px(40),
          s.text_px(15),
          s.shadow_xs(),
        ]),
      c.button("add", "添加", c.Primary, tasks.locked(model.storage), Add)
        |> lusx.inline([s.w(22), s.h_px(40), s.text_px(15)]),
    ])
      |> lusx.inline([s.gap(3), s.w_percent(100)]),
    c.row([
      c.row([
        filter_button("全部", All, model.filter),
        filter_button("待完成", Open, model.filter),
        filter_button("已完成", Completed, model.filter),
      ])
        |> c.segmented(),
      c.spacer(),
      controls.quiet(
        case model.newest_first {
          True -> "最新在前"
          False -> "最早在前"
        },
        ReverseOrder,
        20,
      )
        |> lusx.inline([s.align_right(), s.px(0)]),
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
    theme.light(),
    s.bg_token("surface"),
    s.text_token("text"),
  ])
}

fn filter_button(
  title: String,
  filter: tasks.Filter,
  selected: tasks.Filter,
) -> ui.Node(Msg) {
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
) -> ui.Node(Msg) {
  case storage, list.is_empty(items) {
    tasks.Opening, _ -> ui.text("正在读取本机任务…")
    tasks.ReadFailed(reason), _ ->
      ui.text(reason)
      |> ui.role("alert")
      |> lusx.inline([s.text_px(14), s.text_token("danger")])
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
        s.text_px(14),
        s.text_token("muted"),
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
    True -> "muted"
    False -> "text"
  }
  ui.row([
    controls.action(label, Toggle(task.id), 15, False),
    ui.text(task.title)
      |> lusx.inline([
        s.grow(),
        s.shrink(),
        s.start(),
        s.align_left(),
        s.text_px(15),
        s.text_token(ink),
      ]),
    controls.quiet("删除", Delete(task.id), 16),
  ])
  |> lusx.inline([
    s.w_percent(100),
    s.p(2),
    s.gap(2),
    s.items_center(),
    s.bg_token("panel"),
    s.border_px_token(1, "border_subtle"),
    s.shadow_xs(),
    s.rounded_px(10),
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
          20,
        )
          |> lusx.inline([s.align_left(), s.px(0)]),
        case list.any(items, fn(task) { task.done }) {
          True ->
            controls.quiet("清除已完成", ClearCompleted, 22)
            |> lusx.inline([s.align_right(), s.px(0)])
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
              |> lusx.inline([
                s.text_token("muted"),
                s.text_px(13),
                s.align_left(),
              ]),
            panel,
          ])
          |> lusx.inline([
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
