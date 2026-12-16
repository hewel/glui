import gleam/list
import gleam/string
import glui/effect.{type Effect}
import todos/task_import
import todos/task_store.{type Task, Task}

pub type Filter {
  All
  Open
  Completed
}

pub type Storage {
  Opening
  ReadFailed(String)
  Ready
  Saving
  WriteFailed
}

pub type Model {
  Model(
    tasks: List(Task),
    next_id: Int,
    draft: String,
    filter: Filter,
    newest_first: Bool,
    storage: Storage,
    revision: Int,
    importer: task_import.Model,
    notice: String,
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
  Loaded(Result(String, effect.Error))
  Saved(Int, Result(Nil, effect.Error))
  Retry
  Discard
  NewTask
  Import(task_import.Msg)
}

pub fn init() -> #(Model, Effect(Msg)) {
  #(
    Model([], 1, "", All, True, Opening, 0, task_import.Closed, ""),
    effect.read(task_store.key, Loaded),
  )
}

pub fn locked(storage: Storage) -> Bool {
  case storage {
    Opening | ReadFailed(_) -> True
    _ -> False
  }
}

fn load(model: Model, result: Result(String, effect.Error)) -> Model {
  case result {
    Error(effect.NotFound) ->
      Model(
        ..model,
        tasks: [
          Task(3, "Sort design feedback", False),
          Task(2, "Schedule the next review", False),
          Task(1, "Update project docs", True),
        ],
        next_id: 4,
        storage: Ready,
      )
    Error(_) ->
      Model(
        ..model,
        storage: ReadFailed(
          "Cannot load tasks. Close other copies or check file permissions.",
        ),
      )
    Ok(raw) ->
      case task_store.decode(raw) {
        Error(_) ->
          Model(
            ..model,
            storage: ReadFailed(
              "Invalid task file. The original file is unchanged.",
            ),
          )
        Ok(#(items, newest)) -> {
          let next_id = case items {
            [] -> 1
            [first, ..] -> first.id + 1
          }
          Model(
            ..model,
            tasks: items,
            newest_first: newest,
            next_id: next_id,
            storage: Ready,
          )
        }
      }
  }
}

fn save(model: Model) -> #(Model, Effect(Msg)) {
  persist(model, task_store.encode(model.tasks, model.newest_first))
}

fn persist(model: Model, contents: String) -> #(Model, Effect(Msg)) {
  let revision = model.revision + 1
  case string.code_unit_size(contents) > task_store.max_bytes {
    True -> #(
      Model(..model, revision: revision, storage: WriteFailed),
      effect.none(),
    )
    False -> #(
      Model(..model, revision: revision, storage: Saving, notice: ""),
      effect.persist(task_store.key, contents, fn(result) {
        Saved(revision, result)
      }),
    )
  }
}

fn append(model: Model, title: String) -> Model {
  Model(
    ..model,
    tasks: [Task(model.next_id, title, False), ..model.tasks],
    next_id: model.next_id + 1,
    filter: All,
  )
}

fn add_titles(
  model: Model,
  titles: List(String),
  clear_draft: Bool,
) -> #(Model, Effect(Msg)) {
  let count = list.length(titles)
  case
    list.length(model.tasks) + count > task_store.max_rows
    || model.next_id + count > 9_007_199_254_740_991
  {
    True -> #(
      Model(..model, notice: "Task limit reached. No tasks added."),
      effect.none(),
    )
    False -> {
      let next = list.fold(titles, model, append)
      let contents = task_store.encode(next.tasks, next.newest_first)
      // Leave room for `true` to become `false` in every row and the sort flag.
      case
        string.code_unit_size(contents) + list.length(next.tasks) + 1
        > task_store.max_bytes
      {
        True -> #(
          Model(
            ..model,
            notice: "Task file would exceed 64 KiB. No tasks added.",
          ),
          effect.none(),
        )
        False ->
          persist(
            case clear_draft {
              True -> Model(..next, draft: "")
              False -> next
            },
            contents,
          )
      }
    }
  }
}

pub fn update(model: Model, msg: Msg) -> #(Model, Effect(Msg)) {
  let blocked = locked(model.storage)
  case msg {
    Loaded(result) -> #(load(model, result), effect.none())
    Saved(revision, result) ->
      case revision == model.revision {
        False -> #(model, effect.none())
        True -> {
          let status = case result {
            Ok(_) -> Ready
            Error(_) -> WriteFailed
          }
          #(Model(..model, storage: status), effect.none())
        }
      }
    Retry ->
      case model.storage {
        ReadFailed(_) -> init()
        WriteFailed -> save(model)
        _ -> #(model, effect.none())
      }
    Discard ->
      case model.storage {
        WriteFailed -> init()
        _ -> #(model, effect.none())
      }
    _ if blocked -> #(model, effect.none())
    NewTask -> #(model, effect.focus("draft"))
    Edit(text) ->
      case string.code_unit_size(text) > task_store.max_title {
        True -> #(
          Model(..model, notice: "Task names cannot exceed 512 bytes."),
          effect.none(),
        )
        False -> #(Model(..model, draft: text, notice: ""), effect.none())
      }
    Add ->
      case string.trim(model.draft) {
        "" -> #(model, effect.none())
        title -> add_titles(model, [title], True)
      }
    Toggle(id) -> {
      let tasks =
        list.map(model.tasks, fn(task) {
          case task.id == id {
            True -> Task(..task, done: !task.done)
            False -> task
          }
        })
      save(Model(..model, tasks: tasks))
    }
    Delete(id) ->
      save(
        Model(
          ..model,
          tasks: list.filter(model.tasks, fn(task) { task.id != id }),
        ),
      )
    Show(filter) -> #(Model(..model, filter: filter), effect.none())
    ReverseOrder -> save(Model(..model, newest_first: !model.newest_first))
    SetAll(done) ->
      save(
        Model(
          ..model,
          tasks: list.map(model.tasks, fn(task) { Task(..task, done: done) }),
        ),
      )
    ClearCompleted ->
      save(
        Model(..model, tasks: list.filter(model.tasks, fn(task) { !task.done })),
      )
    Import(message) -> {
      let #(importer, command, titles) =
        task_import.update(model.importer, message)
      let next = Model(..model, importer: importer)
      let command = effect.map(command, Import)
      case titles {
        [] -> #(next, command)
        _ -> {
          let #(saved, write) = add_titles(next, titles, False)
          #(saved, effect.batch([write, command]))
        }
      }
    }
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
