import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import glui/color
import glui/date
import glui/effect
import glui/headless/collection.{Item}
import glui/headless/combobox
import glui/headless/command
import glui/headless/dialog
import glui/headless/disclosure
import glui/headless/layer
import glui/headless/menu
import glui/headless/menubar
import glui/headless/popover
import glui/headless/ui
import glui/rows
import glui/time
import glui/validation

pub type Control {
  Help
  Menu
  PreviewMenu
  Context
  Drawer
  Palette
  Commands
  Owner
  Venue
  Calendar
  Clock
  Accent
  Review
  Reset
}

/// The editable release plan. A typed owner is not a selection until committed.
pub type Draft {
  Draft(
    title: String,
    owner: Option(String),
    owner_query: String,
    venue: String,
    date: date.Date,
    time: time.Time,
    color: color.Color,
    remote: Bool,
    link: String,
    agenda: rows.Rows(String),
    pinned: Bool,
  )
}

/// The latest plan adopted by the user during this session.
pub type Published {
  Published(title: String, schedule: String, entries: Int)
}

/// The studio's controlled editors and session feedback.
pub type Model {
  Model(
    draft: Draft,
    width: Int,
    height: Int,
    ui: ui.State(Control),
    bar: menubar.State,
    restore: String,
    date_cursor: date.Date,
    clock: time.Clock,
    color: String,
    manual: Bool,
    query: String,
    attempted: Bool,
    status: String,
    published: Option(Published),
  )
}

/// User edits, overlay lifecycles, and host subscriptions.
pub type Msg {
  Resize(Int, Int)
  Ui(ui.Event(Control))
  Bar(menubar.Event)
  Title(String)
  AddAgenda
  ShowRemote(Bool)
  Link(String)
  EditAgenda(Int, String)
  RemoveAgenda(Int)
  BrowseDate(date.Date)
  AcceptDate
  Manual(Bool)
  EditClock(time.Clock)
  AcceptClock
  EditColor(String)
  AcceptColor
  Apply
  Confirm
  ConfirmReset
}

/// A starting plan with a leap-boundary date so calendar behavior is easy to see.
pub fn init(width: Int, height: Int) -> #(Model, effect.Effect(Msg)) {
  let draft = default_draft()
  #(
    Model(
      draft: draft,
      width: width,
      height: height,
      ui: ui.init(),
      bar: menubar.init(),
      restore: "",
      date_cursor: draft.date,
      clock: time.clock(draft.time),
      color: color.to_string(draft.color),
      manual: True,
      query: "",
      attempted: False,
      status: "尚未应用计划",
      published: None,
    ),
    effect.none(),
  )
}

fn default_draft() -> Draft {
  let assert Ok(date) = date.new(2028, 2, 28)
  let assert Ok(time) = time.new(9, 30)
  let assert Ok(color) = color.new(0x235c50)
  Draft(
    title: "春季展览发布",
    owner: None,
    owner_query: "",
    venue: "",
    date: date,
    time: time,
    color: color,
    remote: False,
    link: "",
    agenda: rows.new(["核对展签与入口动线"]),
    pinned: False,
  )
}

/// Update the studio and schedule focus changes after the new view mounts.
pub fn update(model: Model, msg: Msg) -> #(Model, effect.Effect(Msg)) {
  let draft = model.draft
  case msg {
    Resize(width, height) -> unchanged(Model(..model, width:, height:))
    Bar(event) -> {
      let #(bar, intent, fx) = menubar.update(model.bar, event, bar_config())
      let model = Model(..model, bar:)
      case intent {
        menubar.MenuOpened("studio-menu") ->
          send(model, ui.Menu(Menu, menu.Open))
        menubar.MenuOpened(_) -> send(model, ui.Menu(PreviewMenu, menu.Open))
        menubar.Closed(reason) -> send(model, ui.CloseAllLayers(reason))
        _ -> #(model, effect.map(fx, Bar))
      }
    }
    Ui(event) -> send(model, event)
    AddAgenda -> add_agenda(model)
    Title(title) -> editing(model, Draft(..draft, title: title))
    ShowRemote(remote) -> editing(model, Draft(..draft, remote: remote))
    Link(link) -> editing(model, Draft(..draft, link: link))
    EditAgenda(key, title) ->
      editing(model, Draft(..draft, agenda: rows.set(draft.agenda, key, title)))
    RemoveAgenda(key) -> #(
      Model(
        ..model,
        draft: Draft(..draft, agenda: rows.remove(draft.agenda, key)),
      ),
      effect.focus("studio-add-agenda"),
    )
    BrowseDate(date) if date == model.date_cursor -> update(model, AcceptDate)
    BrowseDate(date) -> #(
      Model(..model, date_cursor: date),
      effect.focus("studio-day-" <> date.to_string(date)),
    )
    AcceptDate ->
      close(Model(..model, draft: Draft(..draft, date: model.date_cursor)))
    Manual(manual) -> {
      let clock = case time.parse_clock(model.clock) {
        Ok(_) -> model.clock
        Error(_) -> time.clock(draft.time)
      }
      unchanged(Model(..model, manual:, clock:))
    }
    EditClock(clock) -> unchanged(Model(..model, clock: clock))
    AcceptClock ->
      case time.parse_clock(model.clock) {
        Ok(time) -> close(Model(..model, draft: Draft(..draft, time: time)))
        Error(_) -> {
          let id = case int.parse(model.clock.hour) {
            Ok(hour) if hour >= 0 && hour <= 23 -> "studio-clock-minute"
            _ -> "studio-clock-hour"
          }
          #(model, effect.focus(id))
        }
      }
    EditColor(color) -> unchanged(Model(..model, color: color))
    AcceptColor ->
      case color.parse(model.color) {
        Ok(color) -> close(Model(..model, draft: Draft(..draft, color: color)))
        Error(_) -> #(model, effect.focus("studio-color-hex"))
      }
    Apply -> apply(model)
    Confirm -> confirm(model)
    ConfirmReset ->
      close(
        Model(
          ..model,
          draft: default_draft(),
          attempted: False,
          status: "已恢复草稿默认设置",
        ),
      )
  }
}

fn unchanged(model: Model) -> #(Model, effect.Effect(Msg)) {
  #(model, effect.none())
}

fn editing(model: Model, draft: Draft) -> #(Model, effect.Effect(Msg)) {
  unchanged(Model(..model, draft: draft))
}

pub fn open(key: Control) -> Msg {
  Ui(ui.Dialog(key, dialog.Open))
}

pub fn dismiss(key: Control) -> Msg {
  Ui(ui.Dialog(key, dialog.Close(disclosure.Trigger)))
}

fn close(model: Model) {
  send(model, ui.CloseAllLayers(disclosure.Programmatic))
}

fn send(
  model: Model,
  event: ui.Event(Control),
) -> #(Model, effect.Effect(Msg)) {
  let #(store, intent, fx) =
    ui.update(model.ui, event, fn(key) { Some(config(model, key)) })
  let bar = case ui.top_layer(store) {
    Some(Menu) | Some(PreviewMenu) -> model.bar
    _ ->
      case menubar.is_open(model.bar) {
        False -> model.bar
        True -> {
          let #(bar, _, _) =
            menubar.update(
              model.bar,
              menubar.Close(disclosure.OutsideFocus),
              bar_config(),
            )
          bar
        }
      }
  }
  let next = Model(..model, ui: store, bar:)
  // A dialog invoked from a menu replaces it; restore to the surviving trigger.
  let #(next, fx) = case ui.top_layer(store), model.restore {
    None, id if id != "" -> #(
      Model(..next, restore: ""),
      effect.batch([fx, effect.focus(id)]),
    )
    _, _ -> #(next, fx)
  }
  let #(next, actions) = case intent, event {
    ui.NoIntent, ui.Combobox(Venue, combobox.Submit) -> close(next)
    _, _ -> handle(next, intent)
  }
  case fx == effect.none() {
    True -> #(next, actions)
    False -> #(
      next,
      effect.batch([effect.scope("studio", effect.map(fx, Ui)), actions]),
    )
  }
}

fn handle(
  model: Model,
  intent: ui.Intent(Control),
) -> #(Model, effect.Effect(Msg)) {
  let draft = model.draft
  case intent {
    ui.Opened(Help) -> #(model, effect.focus("studio-help-close"))
    ui.Opened(Context) ->
      unchanged(Model(..model, restore: "studio-preview-actions"))
    ui.Opened(Calendar) -> #(
      Model(..model, date_cursor: draft.date),
      effect.focus("studio-day-" <> date.to_string(draft.date)),
    )
    ui.Opened(Clock) -> #(
      Model(..model, clock: time.clock(draft.time), manual: True),
      effect.focus("studio-clock-hour"),
    )
    ui.Opened(Accent) -> #(
      Model(..model, color: color.to_string(draft.color)),
      effect.focus("studio-color-hex"),
    )
    ui.Opened(Palette) -> {
      let #(next, fx) = send(Model(..model, query: ""), ui.Forget(Commands))
      #(next, effect.batch([fx, effect.focus("studio-command-input")]))
    }
    ui.Opened(Drawer) -> #(model, effect.focus("studio-drawer-close"))
    ui.Opened(Review) -> #(model, effect.focus("studio-review-close"))
    ui.Opened(Reset) -> #(model, effect.focus("studio-reset-close"))
    ui.Closed(Commands, _) -> close(model)
    ui.QueryChanged(Commands, query) -> unchanged(Model(..model, query:))
    ui.QueryChanged(Owner, text) -> {
      let owner = case text == draft.owner_query {
        True -> draft.owner
        False -> None
      }
      editing(model, Draft(..draft, owner:, owner_query: text))
    }
    ui.Cleared(Owner) ->
      editing(model, Draft(..draft, owner: None, owner_query: ""))
    ui.Selected(Owner, id) ->
      editing(model, Draft(..draft, owner: Some(id), owner_query: id))
    ui.Cleared(Venue) -> editing(model, Draft(..draft, venue: ""))
    ui.QueryChanged(Venue, text) | ui.Selected(Venue, text) ->
      editing(model, Draft(..draft, venue: text))
    ui.Invoked(source, id) -> {
      let restore = case source {
        Menu -> "studio-menu-trigger"
        PreviewMenu -> "studio-preview-trigger"
        Context -> "studio-preview-actions"
        _ -> "studio-palette-trigger"
      }
      let model = Model(..model, restore:)
      case id {
        "inspect" -> update(model, open(Drawer))
        "review" -> apply(model)
        "reset" -> update(model, open(Reset))
        "agenda" -> add_agenda(model)
        "pin" -> {
          let status = case draft.pinned {
            False -> "已将摘要固定到预览"
            True -> "已取消固定摘要"
          }
          close(
            Model(
              ..model,
              draft: Draft(..draft, pinned: !draft.pinned),
              status:,
            ),
          )
        }
        _ -> panic as "Unknown studio action"
      }
    }
    _ -> unchanged(model)
  }
}

fn add_agenda(model: Model) {
  let draft = model.draft
  let #(agenda, key) = rows.append(draft.agenda, "")
  let #(model, fx) = close(Model(..model, draft: Draft(..draft, agenda:)))
  #(model, effect.batch([fx, effect.focus(agenda_id(key))]))
}

fn apply(model: Model) -> #(Model, effect.Effect(Msg)) {
  let checked = Model(..model, attempted: True)
  case issues(checked.draft) {
    [] -> update(checked, open(Review))
    [first, ..] -> {
      let #(next, fx) = close(Model(..checked, status: "请修正标出的字段"))
      #(next, effect.batch([fx, effect.focus(first.field)]))
    }
  }
}

fn confirm(model: Model) -> #(Model, effect.Effect(Msg)) {
  let draft = model.draft
  let summary =
    Published(
      string.trim(draft.title),
      schedule(draft),
      list.length(rows.items(draft.agenda)),
    )
  close(
    Model(
      ..model,
      status: "已应用发布计划",
      published: Some(summary),
      attempted: False,
    ),
  )
}

/// Validate visible fields in focus order. Hidden remote details do not block submission.
pub fn issues(draft: Draft) -> List(validation.Issue) {
  let base =
    validation.validate(draft, [
      validation.Rule("studio-title", fn(draft: Draft) {
        validation.required(draft.title, "请输入计划名称。")
      }),
      validation.Rule("studio-owner-input", fn(draft: Draft) {
        case draft.owner {
          None -> Some("请选择一位负责人。")
          Some(_) -> None
        }
      }),
      validation.Rule("studio-remote-link", fn(draft: Draft) {
        case draft.remote && !meeting_link(draft.link) {
          True -> Some("请输入以 https:// 开头的会议链接。")
          False -> None
        }
      }),
      validation.Rule("studio-add-agenda", fn(draft: Draft) {
        case rows.items(draft.agenda) {
          [] -> Some("请添加至少一项议程。")
          _ -> None
        }
      }),
    ])
  let agenda =
    list.filter_map(rows.items(draft.agenda), fn(row) {
      case validation.required(row.value, "请输入议程内容，或移除此项。") {
        Some(error) -> Ok(validation.Issue(agenda_id(row.key), error))
        None -> Error(Nil)
      }
    })
  list.append(base, agenda)
}

fn meeting_link(raw: String) -> Bool {
  case string.trim(raw) {
    "https://" <> rest ->
      case string.split(rest, "/") {
        [host, ..] ->
          host != ""
          && !string.contains(rest, " ")
          && !string.contains(rest, "\n")
        [] -> False
      }
    _ -> False
  }
}

/// Stable ID for a keyed agenda editor.
pub fn agenda_id(key: Int) -> String {
  "studio-agenda-" <> int.to_string(key)
}

/// The selected local release date and time, formatted as a concise summary.
pub fn schedule(draft: Draft) -> String {
  date.to_string(draft.date) <> " · " <> time.to_string(draft.time)
}

pub const menu_items = [
  Item("studio-menu", "计划操作", False),
  Item("studio-preview", "预览操作", False),
]

pub fn bar_config() {
  menubar.config("studio-bar", collection.from_items(menu_items))
}

pub fn config(model: Model, key: Control) -> ui.Config(Control) {
  let draft = model.draft
  case key {
    Help ->
      ui.PopoverConfig(
        popover.Config(
          ..popover.config("studio-help"),
          outside_pointer: layer.Block,
        ),
        None,
      )
    Menu ->
      ui.MenuConfig(
        menu.config("studio-menu", [
          menu.action_item("review", "核对并应用", False),
          menu.action_item("inspect", "打开发布摘要", False),
          menu.action_item("reset", "恢复默认设置", draft == default_draft()),
        ]),
        None,
      )
    PreviewMenu | Context -> {
      let pin = case draft.pinned {
        True -> "取消固定摘要"
        False -> "固定摘要"
      }
      let entries = [
        menu.action_item("pin", pin, False),
        menu.action_item("inspect", "打开发布摘要", False),
      ]
      case key {
        Context ->
          ui.MenuConfig(menu.context_config("studio-context", entries), None)
        _ -> ui.MenuConfig(menu.config("studio-preview", entries), None)
      }
    }
    Owner -> {
      let items =
        combobox.filter_items(
          [
            Item("林青", "林青", False),
            Item("吴川", "吴川", False),
            Item("沈然", "沈然 · 休假", True),
            Item("周禾", "周禾", False),
          ],
          draft.owner_query,
        )
      ui.ComboboxConfig(
        combobox.config("studio-owner", items, draft.owner_query, draft.owner),
        None,
      )
    }
    Venue -> {
      let items =
        combobox.filter_items(
          [
            Item("展厅东门", "展厅东门", False),
            Item("展厅工作间", "展厅工作间", False),
            Item("二楼放映室", "二楼放映室", False),
          ],
          draft.venue,
        )
      ui.ComboboxConfig(
        combobox.config("studio-venue", items, draft.venue, Some(draft.venue)),
        None,
      )
    }
    Commands ->
      ui.CommandConfig(command.config(
        "studio-command",
        combobox.filter_items(
          [
            Item("inspect", "打开发布摘要", False),
            Item("review", "核对并应用", False),
            Item("agenda", "添加议程", False),
            Item("reset", "恢复默认设置", False),
          ],
          model.query,
        ),
        model.query,
      ))
    Palette -> ui.DialogConfig(dialog.config("studio-palette"), None)
    Drawer -> ui.DialogConfig(dialog.config("studio-drawer"), None)
    Calendar -> ui.DialogConfig(dialog.config("studio-date"), None)
    Clock -> ui.DialogConfig(dialog.config("studio-clock"), None)
    Accent -> ui.DialogConfig(dialog.config("studio-accent"), None)
    Review ->
      ui.DialogConfig(
        dialog.Config(
          ..dialog.config("studio-review"),
          dismiss_on_outside: False,
        ),
        None,
      )
    Reset ->
      ui.DialogConfig(
        dialog.Config(
          ..dialog.config("studio-reset"),
          dismiss_on_outside: False,
        ),
        None,
      )
  }
}
