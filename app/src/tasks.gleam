import gleam/list
import gleam/string

pub type Task {
  Task(id: Int, title: String, done: Bool)
}

pub type Filter {
  All
  Open
  Completed
}

pub type Model {
  Model(
    tasks: List(Task),
    next_id: Int,
    draft: String,
    filter: Filter,
    newest_first: Bool,
  )
}

pub type Msg {
  Edit(String)
  Add
  Toggle(Int)
  Delete(Int)
  Show(Filter)
  ReverseOrder
  SetAll(Bool)
  ClearCompleted
}

pub fn init() -> Model {
  Model(
    tasks: [
      Task(3, "整理本周的设计反馈", False),
      Task(2, "确认下次评审时间", False),
      Task(1, "更新项目文档", True),
    ],
    next_id: 4,
    draft: "",
    filter: All,
    newest_first: True,
  )
}

pub fn update(model: Model, msg: Msg) -> Model {
  case msg {
    Edit(text) -> Model(..model, draft: text)
    Add -> {
      let title = string.trim(model.draft)
      case title == "" {
        True -> model
        False ->
          Model(
            ..model,
            tasks: [Task(model.next_id, title, False), ..model.tasks],
            next_id: model.next_id + 1,
            draft: "",
            filter: All,
          )
      }
    }
    Toggle(id) -> {
      let tasks =
        list.map(model.tasks, fn(task) {
          case task.id == id {
            True -> Task(..task, done: !task.done)
            False -> task
          }
        })
      Model(..model, tasks: tasks)
    }
    Delete(id) ->
      Model(
        ..model,
        tasks: list.filter(model.tasks, fn(task) { task.id != id }),
      )
    Show(filter) -> Model(..model, filter: filter)
    ReverseOrder -> Model(..model, newest_first: !model.newest_first)
    SetAll(done) ->
      Model(
        ..model,
        tasks: list.map(model.tasks, fn(task) { Task(..task, done: done) }),
      )
    ClearCompleted ->
      Model(..model, tasks: list.filter(model.tasks, fn(task) { !task.done }))
  }
}

pub fn visible(
  tasks: List(Task),
  filter: Filter,
  newest_first: Bool,
) -> List(Task) {
  let selected = case filter {
    All -> tasks
    Open -> list.filter(tasks, fn(task) { !task.done })
    Completed -> list.filter(tasks, fn(task) { task.done })
  }
  case newest_first {
    True -> selected
    False -> list.reverse(selected)
  }
}

pub fn progress(tasks: List(Task)) -> #(Int, Int) {
  let done =
    list.fold(tasks, 0, fn(count, task) {
      case task.done {
        True -> count + 1
        False -> count
      }
    })
  #(done, list.length(tasks))
}
