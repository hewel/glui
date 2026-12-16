import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import glui/color
import glui/components as c
import glui/date
import glui/effect
import glui/forms
import glui/forms/pickers as p
import glui/overlay as o
import glui/rows
import glui/time
import glui/validation

/// The studio's mutually exclusive floating surfaces.
pub type Panel {
  Help
  Menu
  Context(Int, Int)
  Drawer
  Command
  Calendar
  Clock
  Accent
  Review
  Reset
}

/// An overlay and the control to focus when it closes.
pub type Layer {
  Layer(panel: Panel, opener: String)
}

/// Commands available from more than one overlay.
pub type Action {
  Inspect
  RequestReview
  TogglePin
  AddAgenda
  ResetDraft
}

/// The editable release plan. A typed owner is not a selection until committed.
pub type Draft {
  Draft(
    title: String,
    owner: Option(String),
    owner_lookup: forms.Lookup,
    venue: forms.Lookup,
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
    viewport: o.Viewport,
    layer: Option(Layer),
    date_cursor: date.Date,
    clock: time.Clock,
    color: String,
    query: forms.Lookup,
    attempted: Bool,
    status: String,
    published: Option(Published),
  )
}

/// User edits, overlay lifecycles, and host subscriptions.
pub type Msg {
  Resize(Int, Int)
  Open(Panel, String)
  Dismiss
  Focus(String)
  Run(Action)
  Title(String)
  OwnerLookup(forms.Lookup)
  OwnerPick(c.Choice(String))
  VenueLookup(forms.Lookup)
  VenuePick(c.Choice(String))
  VenueSubmit
  ShowRemote(Bool)
  Link(String)
  EditAgenda(Int, String)
  RemoveAgenda(Int)
  BrowseDate(date.Date, Bool)
  SelectDate(date.Date)
  EditClock(time.Clock)
  AcceptClock
  EditColor(String)
  AcceptColor
  Search(forms.Lookup)
  Apply
  Confirm
  ConfirmReset
  Ignore
}

/// A starting plan with a leap-boundary date so calendar behavior is easy to see.
pub fn init(viewport: o.Viewport) -> #(Model, effect.Effect(Msg)) {
  let draft = default_draft()
  #(
    Model(
      draft: draft,
      viewport: viewport,
      layer: None,
      date_cursor: draft.date,
      clock: time.clock(draft.time),
      color: color.to_string(draft.color),
      query: forms.lookup("", True),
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
    owner_lookup: forms.lookup("", False),
    venue: forms.lookup("", False),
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
    Resize(width, height) ->
      unchanged(Model(..model, viewport: o.Viewport(width, height)))
    Open(panel, opener) -> open(model, panel, opener)
    Dismiss -> close(model)
    Focus(id) -> #(model, effect.focus(id))
    Run(action) -> run(model, action)
    Title(title) -> editing(model, Draft(..draft, title: title))
    OwnerLookup(next) -> {
      let owner = case
        forms.lookup_text(next) == forms.lookup_text(draft.owner_lookup)
      {
        True -> draft.owner
        False -> None
      }
      editing(model, Draft(..draft, owner: owner, owner_lookup: next))
    }
    OwnerPick(item) ->
      editing(
        model,
        Draft(
          ..draft,
          owner: Some(item.value),
          owner_lookup: forms.lookup(item.label, False),
        ),
      )
    VenueLookup(next) -> editing(model, Draft(..draft, venue: next))
    VenuePick(item) ->
      editing(model, Draft(..draft, venue: forms.lookup(item.value, False)))
    VenueSubmit ->
      editing(model, Draft(..draft, venue: forms.close_lookup(draft.venue)))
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
    BrowseDate(date, focus) -> #(Model(..model, date_cursor: date), case focus {
      True -> effect.focus(p.day_id("studio-day", date))
      False -> effect.none()
    })
    SelectDate(date) -> close(Model(..model, draft: Draft(..draft, date: date)))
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
        Error(_) -> #(model, effect.focus("studio-color-value"))
      }
    Search(query) -> unchanged(Model(..model, query: query))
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
    Ignore -> unchanged(model)
  }
}

fn unchanged(model: Model) -> #(Model, effect.Effect(Msg)) {
  #(model, effect.none())
}

fn editing(model: Model, draft: Draft) -> #(Model, effect.Effect(Msg)) {
  unchanged(Model(..model, draft: draft))
}

fn origin(model: Model, fallback: String) -> String {
  case model.layer {
    Some(layer) -> layer.opener
    None -> fallback
  }
}

fn close(model: Model) -> #(Model, effect.Effect(Msg)) {
  case model.layer {
    Some(Layer(opener: "", ..)) -> unchanged(Model(..model, layer: None))
    Some(layer) -> #(Model(..model, layer: None), effect.focus(layer.opener))
    None -> unchanged(model)
  }
}

fn open(
  model: Model,
  panel: Panel,
  opener: String,
) -> #(Model, effect.Effect(Msg)) {
  let draft = model.draft
  let model = case panel {
    Calendar -> Model(..model, date_cursor: draft.date)
    Clock -> Model(..model, clock: time.clock(draft.time))
    Accent -> Model(..model, color: color.to_string(draft.color))
    Command -> Model(..model, query: forms.lookup("", True))
    _ -> model
  }
  let panel_surface = surface(panel)
  let first = case panel {
    Menu -> o.menu_focus(panel_surface, menu_actions(draft))
    Context(_, _) -> o.menu_focus(panel_surface, context_actions(draft))
    Command -> o.palette_input_id(panel_surface)
    Calendar -> p.day_id("studio-day", draft.date)
    Clock -> "studio-clock-hour"
    Accent -> "studio-color-value"
    _ -> o.close_id(panel_surface)
  }
  #(
    Model(
      ..model,
      draft: Draft(
        ..draft,
        owner_lookup: forms.close_lookup(draft.owner_lookup),
        venue: forms.close_lookup(draft.venue),
      ),
      layer: Some(Layer(panel, opener)),
    ),
    effect.focus(first),
  )
}

fn run(model: Model, action: Action) -> #(Model, effect.Effect(Msg)) {
  let draft = model.draft
  let opener = origin(model, "studio-ops")
  case action {
    Inspect -> open(model, Drawer, opener)
    RequestReview -> apply(model)
    TogglePin -> {
      let pinned = !draft.pinned
      let status = case pinned {
        True -> "已将摘要固定到预览"
        False -> "已取消固定摘要"
      }
      close(
        Model(..model, draft: Draft(..draft, pinned: pinned), status: status),
      )
    }
    AddAgenda -> {
      let #(agenda, key) = rows.append(draft.agenda, "")
      #(
        Model(..model, draft: Draft(..draft, agenda: agenda), layer: None),
        effect.focus(agenda_id(key)),
      )
    }
    ResetDraft -> open(model, Reset, opener)
  }
}

fn apply(model: Model) -> #(Model, effect.Effect(Msg)) {
  let checked = Model(..model, attempted: True)
  case issues(checked.draft) {
    [] -> open(checked, Review, origin(model, "studio-apply"))
    [first, ..] -> #(
      Model(..checked, layer: None, status: "请修正标出的字段"),
      effect.focus(first.field),
    )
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
      validation.Rule("studio-owner", fn(draft: Draft) {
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

/// Owners correspond to enabled, identifiable members of the example team.
pub fn owners() -> List(c.Choice(String)) {
  [
    c.Choice("lin", "林青", "林青", False),
    c.Choice("wu", "吴川", "吴川", False),
    c.Choice("shen", "沈然", "沈然 · 休假", True),
    c.Choice("zhou", "周禾", "周禾", False),
  ]
}

/// Suggested venues; arbitrary additional venue names are accepted.
pub fn venues() -> List(c.Choice(String)) {
  [
    c.Choice("hall", "展厅东门", "展厅东门", False),
    c.Choice("workshop", "展厅工作间", "展厅工作间", False),
    c.Choice("studio", "二楼放映室", "二楼放映室", False),
  ]
}

fn panel_surface(
  id: String,
  title: String,
  width: Int,
  height: Int,
) -> o.Surface {
  o.Surface(id, title, "关闭 " <> title, width, height)
}

/// Identify and size each surface using the same values for rendering and focus.
pub fn surface(panel: Panel) -> o.Surface {
  case panel {
    Help -> panel_surface("studio-help", "使用指南", 320, 222)
    Menu -> panel_surface("studio-menu", "计划操作", 240, 228)
    Context(_, _) -> panel_surface("studio-context", "预览操作", 230, 180)
    Drawer -> panel_surface("studio-drawer", "发布摘要", 380, 0)
    Command -> panel_surface("studio-palette", "查找命令", 468, 350)
    Calendar -> panel_surface("studio-calendar", "选择发布日期", 368, 412)
    Clock -> panel_surface("studio-time", "选择发布时间", 340, 278)
    Accent -> panel_surface("studio-color", "选择主题色", 340, 278)
    Review -> panel_surface("studio-review", "应用发布计划", 416, 268)
    Reset -> panel_surface("studio-reset", "恢复默认设置？", 376, 190)
  }
}

/// The dropdown's action order also determines its keyboard navigation.
pub fn menu_actions(draft: Draft) -> List(c.Choice(Action)) {
  [
    c.Choice("review", RequestReview, "核对并应用", False),
    c.Choice("inspect", Inspect, "打开发布摘要", False),
    c.Choice("reset", ResetDraft, "恢复默认设置", draft == default_draft()),
  ]
}

/// Only actions on the current preview are presented in its context menu.
pub fn context_actions(draft: Draft) -> List(c.Choice(Action)) {
  let pin = case draft.pinned {
    True -> "取消固定摘要"
    False -> "固定摘要"
  }
  [
    c.Choice("pin", TogglePin, pin, False),
    c.Choice("inspect", Inspect, "打开发布摘要", False),
  ]
}

/// Actions searchable in the global command palette.
pub fn commands() -> List(c.Choice(Action)) {
  [
    c.Choice("inspect", Inspect, "打开发布摘要", False),
    c.Choice("review", RequestReview, "核对并应用", False),
    c.Choice("agenda", AddAgenda, "添加议程", False),
    c.Choice("reset", ResetDraft, "恢复默认设置", False),
  ]
}
