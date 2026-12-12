import controls
import gleam/int
import gleam/list
import lusx
import lusx/style as s
import tasks.{
  type Model, type Msg, type Task, Add, All, ClearCompleted, Completed, Delete,
  Edit, Open, ReverseOrder, SetAll, Show, Toggle,
}
import ui

pub const window = #("我的待办", 560, 640)

pub fn init() -> Model {
  tasks.init()
}

pub fn update(model: Model, msg: Msg) -> Model {
  tasks.update(model, msg)
}

pub fn view(model: Model) -> ui.Node(Msg) {
  ui.column([
    ui.row([
      ui.text("我的待办") |> lusx.inline([s.start(), s.w(83), s.text_px(30)]),
      ui.text(summary(model.tasks))
        |> lusx.inline([s.w(41), s.text_px(15), s.text_color(0x336354)]),
    ])
      |> lusx.inline([s.h(12)]),
    ui.row([
      ui.input(
        model.draft,
        placeholder: "写下新任务，按回车添加",
        on_change: Edit,
        submit: Add,
      )
        |> lusx.inline([
          s.start(),
          s.w(99),
          s.h(12),
          s.p(4),
          s.bg(0xffffff),
          s.rounded_px(12),
          s.text_px(17),
          s.text_color(0x203831),
        ]),
      ui.button("添加")
        |> ui.on_click(Add)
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
      |> lusx.inline([s.gap(3)]),
    ui.row([
      controls.action("全部", Show(All), 17, model.filter == All),
      controls.action("待完成", Show(Open), 20, model.filter == Open),
      controls.action("已完成", Show(Completed), 20, model.filter == Completed),
      ui.text("") |> lusx.inline([s.w(29)]),
      controls.quiet(
        case model.newest_first {
          True -> "最新在前"
          False -> "最早在前"
        },
        ReverseOrder,
        30,
      ),
    ])
      |> lusx.inline([s.gap(2)]),
    results(
      tasks.visible(model.tasks, model.filter, model.newest_first),
      model.filter,
    ),
    actions(model.tasks),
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

fn results(items: List(Task), filter: tasks.Filter) -> ui.Node(Msg) {
  case list.is_empty(items) {
    True -> {
      let hint = case filter {
        All -> "还没有任务，添加第一条吧"
        Open -> "全部完成了"
        Completed -> "还没有已完成的任务"
      }
      ui.text(hint)
      |> lusx.inline([s.w(124), s.h(32), s.text_px(17), s.text_color(0x536861)])
    }
    False ->
      ui.keyed_list(items: items, key: fn(task) { task.id }, render: task_row)
      |> lusx.inline([s.gap(2)])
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
      |> lusx.inline([s.w(80), s.start(), s.text_px(17), s.text_color(ink)]),
    controls.quiet("删除", Delete(task.id), 16),
  ])
  |> lusx.inline([s.p(2), s.gap(2), s.bg(0xffffff), s.rounded_px(14)])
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
        ui.text("") |> lusx.inline([s.w(70)]),
        case list.any(items, fn(task) { task.done }) {
          True -> controls.quiet("清除已完成", ClearCompleted, 30)
          False -> ui.text("") |> lusx.inline([s.w(30)])
        },
      ])
    }
  }
}
