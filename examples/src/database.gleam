import gleam/float
import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import glui
import glui/data
import glui/effect.{type Effect}
import glui/native
import glui/style as s
import glui/subscription
import glui_shadcn/badge
import glui_shadcn/button
import glui_shadcn/card
import glui_shadcn/input
import glui_shadcn/layout
import glui_shadcn/table
import glui_shadcn/textarea
import glui_shadcn/tokens as t
import glui_shadcn/typography

import lui_theme

/// Native window title and initial size in logical pixels.
pub const window = #("SQLite 工作台", 1100, 760)

/// Database effects open only named databases in this application's sandbox.
pub const permissions = ["database"]

const page_size = 24

const max_offset = 100_000

const sql_limit = 65_536

const tables_sql =
  "SELECT name AS 表名, type AS 类型 FROM sqlite_schema WHERE type IN ('table', 'view') ORDER BY name;"

const large_sql =
  "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n + 1 FROM seq WHERE n < 100000) SELECT n AS 编号, printf('记录 %06d', n) AS 标签 FROM seq ORDER BY n;"

type Connection {
  Closed
  Open(String)
}

type Status {
  Ready(String)
  Busy(String)
  Failed(String)
}

type Results {
  Results(sql: String, offset: Int, page: effect.Page)
}

/// A named database, SQL draft, and at most one bounded result page.
pub opaque type Model {
  Model(
    name: String,
    connection: Connection,
    sql: String,
    results: Option(Results),
    column: Int,
    width: Int,
    height: Int,
    status: Status,
  )
}

/// Workbench interactions and asynchronous SQLite completions.
pub opaque type Msg {
  Resize(Int, Int)
  Name(String)
  Connect
  Connected(String, Result(effect.Page, effect.Error))
  Disconnect
  Edit(String)
  Example(String)
  RunQuery
  RunStatement
  StatementFinished(Result(Int, effect.Error))
  MovePage(Int)
  QueryFinished(String, Int, Result(effect.Page, effect.Error))
  MoveColumns(Int)
}

/// Start disconnected. A new database is persisted on its first successful write.
pub fn init() -> #(Model, Effect(Msg)) {
  idle(Model(
    "workspace.db",
    Closed,
    tables_sql,
    None,
    0,
    window.1,
    window.2,
    Ready("未连接"),
  ))
}

/// Track the logical viewport and provide Ctrl+Enter for read-only execution.
pub fn subscriptions(_model: Model) -> subscription.Subscription(Msg) {
  subscription.batch([
    subscription.resize(Resize),
    subscription.key("Ctrl+Enter", RunQuery),
  ])
}

fn idle(model: Model) -> #(Model, Effect(Msg)) {
  #(model, effect.none())
}

fn busy(model: Model) -> Bool {
  case model.status {
    Busy(_) -> True
    _ -> False
  }
}

fn can_run(model: Model) -> Bool {
  model.connection != Closed
  && !busy(model)
  && string.code_unit_size(model.sql) <= sql_limit
  && string.trim(model.sql) != ""
}

fn failure(
  model: Model,
  operation: String,
  error: effect.Error,
) -> #(Model, Effect(Msg)) {
  let reason = case error {
    effect.InvalidPath -> "请使用不包含目录的数据库名称。"
    effect.PermissionDenied -> "没有权限，请检查此应用的数据库访问权限或语句。"
    effect.Timeout -> "执行超时，请缩小查询范围后重试。"
    effect.NotFound -> "未找到"
    effect.AlreadyExists -> "已存在"
    effect.Network(message)
    | effect.Io(message)
    | effect.Clipboard(message)
    | effect.InvalidRequest(message)
    | effect.Database(message)
    | effect.Platform(message) -> message
  }
  idle(Model(..model, status: Failed(operation <> "：" <> reason)))
}

fn query(
  model: Model,
  database: String,
  sql: String,
  offset: Int,
) -> #(Model, Effect(Msg)) {
  #(
    Model(..model, status: Busy("正在查询…")),
    native.db_page(database, sql, offset, page_size, fn(result) {
      QueryFinished(sql, offset, result)
    }),
  )
}

fn next_offset(results: Results) -> Bool {
  results.page.has_more && results.offset + page_size <= max_offset
}

fn column_span(width: Int) -> Int {
  int.min(7, int.max(1, { width - 96 } / 156))
}

fn column_start(requested: Int, columns: Int, width: Int) -> Int {
  let span = column_span(width)
  int.min(int.max(0, requested), int.max(0, { columns - 1 } / span * span))
  / span
  * span
}

/// Execute one statement at a time. Pagination reuses only the last successful read query.
pub fn update(model: Model, msg: Msg) -> #(Model, Effect(Msg)) {
  case msg {
    Resize(width, height) -> {
      let columns = case model.results {
        Some(results) -> list.length(results.page.columns)
        None -> 0
      }
      idle(
        Model(
          ..model,
          width: width,
          height: height,
          column: column_start(model.column, columns, width),
        ),
      )
    }
    Connected(database, Ok(_)) -> #(
      Model(
        ..model,
        name: database,
        connection: Open(database),
        status: Ready("已连接"),
      ),
      effect.focus("sql-editor"),
    )
    Connected(_, Error(error)) -> failure(model, "无法打开数据库", error)
    StatementFinished(Ok(count)) ->
      idle(
        Model(
          ..model,
          results: None,
          column: 0,
          status: Ready("语句执行完成 · 影响 " <> int.to_string(count) <> " 行"),
        ),
      )
    StatementFinished(Error(error)) -> failure(model, "执行失败", error)
    QueryFinished(_, _, Error(error)) -> failure(model, "查询失败", error)
    QueryFinished(sql, offset, Ok(page)) -> {
      let column = case model.results {
        Some(previous) if previous.sql == sql && previous.offset != offset ->
          column_start(model.column, list.length(page.columns), model.width)
        _ -> 0
      }
      idle(
        Model(
          ..model,
          results: Some(Results(sql, offset, page)),
          column: column,
          status: Ready("查询完成"),
        ),
      )
    }
    _ ->
      case busy(model) {
        True -> idle(model)
        False -> action(model, msg)
      }
  }
}

fn action(model: Model, msg: Msg) -> #(Model, Effect(Msg)) {
  case msg, model.connection {
    Name(name), Closed -> idle(Model(..model, name: name, status: Ready("未连接")))
    Connect, Closed -> {
      let name = string.trim(model.name)
      case name {
        "" -> idle(Model(..model, status: Failed("请输入数据库名称。")))
        _ -> #(
          Model(..model, status: Busy("正在打开数据库…")),
          native.db_page(name, "SELECT 1", 0, 1, fn(result) {
            Connected(name, result)
          }),
        )
      }
    }
    Disconnect, Open(_) -> #(
      Model(
        ..model,
        connection: Closed,
        results: None,
        column: 0,
        status: Ready("已断开连接"),
      ),
      effect.focus("db-name"),
    )
    Edit(sql), _ ->
      case string.code_unit_size(sql) <= sql_limit {
        True -> idle(Model(..model, sql: sql))
        False -> idle(Model(..model, status: Failed("SQL 语句最多 64 KiB。")))
      }
    Example(sql), Open(_) -> #(
      Model(..model, sql: sql),
      effect.focus("sql-editor"),
    )
    RunQuery, Open(database) ->
      case can_run(model) {
        True -> query(model, database, model.sql, 0)
        False -> idle(model)
      }
    RunStatement, Open(database) ->
      case can_run(model) {
        True -> #(
          Model(..model, status: Busy("正在执行语句…")),
          native.db_execute(database, model.sql, [], StatementFinished),
        )
        False -> idle(model)
      }
    MovePage(direction), Open(database) -> move_page(model, database, direction)
    MoveColumns(direction), _ ->
      case model.results {
        Some(results) ->
          idle(
            Model(
              ..model,
              column: column_start(
                model.column + direction * column_span(model.width),
                list.length(results.page.columns),
                model.width,
              ),
            ),
          )
        None -> idle(model)
      }
    _, _ -> idle(model)
  }
}

fn move_page(
  model: Model,
  database: String,
  direction: Int,
) -> #(Model, Effect(Msg)) {
  case model.results {
    Some(results) ->
      case direction {
        -1 if results.offset > 0 ->
          query(model, database, results.sql, results.offset - page_size)
        1 ->
          case next_offset(results) {
            True ->
              query(model, database, results.sql, results.offset + page_size)
            False -> idle(model)
          }
        _ -> idle(model)
      }
    None -> idle(model)
  }
}

/// Render connection state, a native SQL editor, and bounded rows and columns.
pub fn view(model: Model) -> glui.Node(Msg) {
  layout.column([
    layout.column([
      typography.heading(1, "SQLite 工作台") |> glui.style([s.text_px(24)]),
      muted("在应用沙箱中打开数据库，查询数据或执行单条 SQL 语句。"),
    ])
      |> glui.style([s.gap(1)]),
    connection_bar(model),
    query_editor(model),
    status_view(model),
    results_pane(model),
  ])
  |> glui.role("main")
  |> glui.prevent_close(busy(model))
  |> glui.style([
    s.bg_token("surface"),
    s.text_token("text"),
    s.w_percent(100),
    s.h_percent(100),
    s.p(6),
    s.gap(3),
    s.scroll(),
    s.at_max_width(760, [s.p(3), s.gap(2)]),
  ])
  |> lui_theme.dark()
}

fn connection_bar(model: Model) -> glui.Node(Msg) {
  case model.connection {
    Closed ->
      row([
        input.input_with(
          input.Config(
            ..input.config("db-name", "数据库名称", model.name, Name),
            placeholder: "例如 workspace.db",
            disabled: busy(model),
            on_submit: Some(Connect),
          ),
          input.styles(),
        )
          |> glui.style([s.w(82), s.shrink(), s.min_w(32)]),
        action_button("db-open", "打开数据库", button.Default, busy(model), Connect),
        muted("新数据库会在首次成功写入时保存"),
      ])
      |> glui.style([s.wrap(), s.gap(2)])
    Open(database) ->
      row([
        badge.badge_with(badge.Success, "已连接", badge.styles()),
        typography.small(database)
          |> glui.style([s.truncate(), s.shrink(), s.min_w(0)]),
        layout.spacer(),
        action_button(
          "db-close",
          "断开连接",
          button.Secondary,
          busy(model),
          Disconnect,
        ),
      ])
  }
}

fn query_editor(model: Model) -> glui.Node(Msg) {
  let unavailable = model.connection == Closed || busy(model)
  let runnable = can_run(model)
  card.card([
    group("SQL 示例", [
      typography.heading(3, "SQL 编辑器") |> glui.style([s.text_px(15)]),
      layout.spacer(),
      action_button(
        "db-schema",
        "表与视图",
        button.Ghost,
        unavailable,
        Example(tables_sql),
      ),
      action_button(
        "db-large",
        "十万行示例",
        button.Ghost,
        unavailable,
        Example(large_sql),
      ),
    ]),
    textarea.textarea_with(
      textarea.Config(
        ..textarea.config("sql-editor", "SQL 语句", model.sql, Edit),
        placeholder: "输入一条 SQL 语句…",
        disabled: unavailable,
        on_submit: Some(RunQuery),
      ),
      textarea.styles(),
    )
      |> glui.style([s.h(20)]),
    group("执行 SQL", [
      action_button("db-query", "查询", button.Default, !runnable, RunQuery),
      action_button(
        "db-execute",
        "执行语句",
        button.Secondary,
        !runnable,
        RunStatement,
      ),
      muted("查询只读；建表与修改请用「执行语句」。分页查询请使用 ORDER BY。"),
    ]),
  ])
  |> glui.style([s.p(3), s.gap(2)])
}

fn results_pane(model: Model) -> glui.Node(Msg) {
  let content = case model.results {
    None ->
      layout.column([
        typography.heading(3, "查询结果") |> glui.style([s.text_px(15)]),
        muted(case model.connection {
          Closed -> "打开数据库后可以执行查询。"
          Open(_) -> "运行查询后，结果会显示在这里。"
        }),
      ])
      |> glui.style([s.gap(2)])
    Some(results) ->
      layout.column([
        group("结果翻页", [
          typography.heading(3, "查询结果") |> glui.style([s.text_px(15)]),
          muted(row_range(results)),
          case results.page.has_more && !next_offset(results) {
            True -> muted("已达到可浏览行数上限，请缩小查询范围。")
            False -> glui.column([])
          },
          layout.spacer(),
          action_button(
            "db-prev",
            "上一页",
            button.Ghost,
            busy(model) || results.offset == 0,
            MovePage(-1),
          ),
          action_button(
            "db-next",
            "下一页",
            button.Ghost,
            busy(model) || !next_offset(results),
            MovePage(1),
          ),
        ]),
        layout.column([
          column_controls(model, results),
          result_table(model, results),
        ])
          |> glui.style([s.gap(2), s.grow()]),
        case model.sql == results.sql {
          True -> glui.column([])
          False -> muted("当前显示上次查询的结果；翻页不会执行编辑器中的新语句。")
        },
      ])
      |> glui.style([s.gap(1)])
  }
  card.card([content]) |> glui.style([s.p(3), s.gap(2), s.grow(), s.min_h(20)])
}

fn row_range(results: Results) -> String {
  let count = list.length(results.page.rows)
  case count {
    0 -> "没有结果行"
    _ ->
      "第 "
      <> int.to_string(results.offset + 1)
      <> "–"
      <> int.to_string(results.offset + count)
      <> " 行"
  }
}

fn column_controls(model: Model, results: Results) -> glui.Node(Msg) {
  let count = list.length(results.page.columns)
  let span = column_span(model.width)
  case count > span {
    False -> glui.column([])
    True ->
      group("浏览结果列", [
        action_button(
          "db-columns-prev",
          "上一组列",
          button.Ghost,
          busy(model) || model.column == 0,
          MoveColumns(-1),
        ),
        action_button(
          "db-columns-next",
          "下一组列",
          button.Ghost,
          busy(model) || model.column + span >= count,
          MoveColumns(1),
        ),
        muted(
          "第 "
          <> int.to_string(model.column + 1)
          <> "–"
          <> int.to_string(int.min(count, model.column + span))
          <> " 列，共 "
          <> int.to_string(count)
          <> " 列",
        ),
      ])
  }
}

fn result_table(model: Model, results: Results) -> glui.Node(Msg) {
  let names =
    results.page.columns
    |> list.drop(model.column)
    |> list.take(column_span(model.width))
  let width =
    int.min(
      360,
      int.max(120, { model.width - 96 } / int.max(1, list.length(names))),
    )
  let columns =
    list.index_map(names, fn(title, position) {
      let index = model.column + position
      data.Column(int.to_string(index), title, width, fn(row) {
        case list.first(list.drop(row, index)) {
          Ok(value) -> cell(value)
          Error(_) -> glui.text("")
        }
      })
    })
  let rows =
    list.index_map(results.page.rows, fn(row, position) {
      data.Row(int.to_string(results.offset + position), row)
    })
  table.table("db-results", "没有记录", columns, rows)
  |> glui.label("SQLite 查询结果表")
  |> glui.style([s.h_px(int.max(124, model.height - 464))])
}

fn cell(value: effect.SqlValue) -> glui.Node(Msg) {
  let #(text, styles) = case value {
    effect.SqlNull -> #("NULL", [s.text_token("muted")])
    effect.SqlInt(number) -> #(int.to_string(number), [s.align_right()])
    effect.SqlFloat(number) -> #(float.to_string(number), [s.align_right()])
    effect.SqlText(text) -> #(text, [])
    effect.SqlBlob(encoded) -> #(
      "BLOB "
        <> string.slice(encoded, 0, 32)
        <> case string.code_unit_size(encoded) > 32 {
        True -> "…"
        False -> ""
      },
      [s.text_token("muted")],
    )
  }
  typography.text(text) |> glui.style([s.truncate(), s.text_px(14), ..styles])
}

fn status_view(model: Model) -> glui.Node(Msg) {
  case model.status {
    Ready(text) | Busy(text) -> muted(text) |> glui.role("status")
    Failed(text) ->
      row([
        typography.small("操作失败") |> glui.style([s.text_token("danger")]),
        typography.text(text)
          |> glui.style([s.min_w(0), s.grow(), s.text_wrap()]),
      ])
      |> glui.role("alert")
      |> glui.style([s.items_start()])
  }
}

fn muted(text: String) -> glui.Node(msg) {
  typography.muted(text) |> glui.style([s.text_px(13)])
}

fn row(children) {
  layout.row(children)
  |> glui.style([t.gap(t.Space3), s.items_center(), s.start()])
}

fn group(label, children) {
  row(children)
  |> glui.role("group")
  |> glui.label(label)
  |> glui.style([t.gap(t.Space2), s.wrap()])
}

fn action_button(id, text, variant, disabled, msg) {
  button.button_with(
    button.Config(id, variant, button.DefaultSize(t.Md), disabled, msg, [
      glui.text(text),
    ]),
    button.styles(),
  )
}
