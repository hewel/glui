import gleam/int
import gleam/option.{type Option, None, Some}
import gleam/string
import glui/effect
import glui/headless/collection
import glui/headless/navigation
import glui/headless/part
import glui/headless/select
import glui/headless/tabs
import glui/headless/ui
import glui_shadcn/alert

pub type Page {
  Workbench
  Forms
  Layout
  Media
  Feedback
}

pub type Tab {
  Plan
  History
}

pub type Format {
  InPerson
  Remote
}

pub type Room {
  MainRoom
  Studio
  Archive
}

pub type Field {
  Name
  Notes
  Guests
  Pin
}

pub type Draft {
  Draft(
    name: String,
    notes: String,
    guests: String,
    pin: String,
    room: Room,
    format: Format,
    captions: Bool,
    reminder: Bool,
    zoom: Int,
  )
}

pub type Snapshot {
  Snapshot(
    name: String,
    notes: String,
    guests: Int,
    room: Room,
    format: Format,
    captions: Bool,
    reminder: Bool,
    zoom: Int,
  )
}

pub type Job {
  Idle
  Running(Snapshot, Int)
  Done(Snapshot)
}

pub type Notice {
  Notice(title: String, body: String, tone: alert.Variant)
}

pub type Model {
  Model(
    page: Page,
    tab: Tab,
    draft: Draft,
    job: Job,
    history: List(Snapshot),
    show_errors: Bool,
    room_select: select.State,
    feedback: ui.State(String),
    notice: Option(Notice),
  )
}

pub type Msg {
  Navigate(Page)
  ShowTab(Tab)
  Edit(Field, String)
  RoomEvent(select.Event)
  ChooseFormat(Format)
  Caption(Bool)
  Remind(Bool)
  Zoom(Int)
  Reset
  Apply
  StartPreview
  AdvancePreview
  CancelPreview
  FeedbackEvent(ui.Event(String))
  ExampleNotice
  DismissNotice
  Copy
  Copied(Result(Nil, effect.Error))
  Save(Snapshot)
  Saved(Result(Nil, effect.Error))
}

fn defaults() -> Draft {
  Draft(
    name: "产品设计评审",
    notes: "讨论侧边栏、键盘操作和窄窗口下的布局。",
    guests: "6",
    pin: "",
    room: MainRoom,
    format: InPerson,
    captions: True,
    reminder: False,
    zoom: 75,
  )
}

pub fn init() -> #(Model, effect.Effect(Msg)) {
  #(
    Model(
      Workbench,
      Plan,
      defaults(),
      Idle,
      [],
      False,
      select.init(),
      ui.init(),
      None,
    ),
    effect.none(),
  )
}

pub fn update(model: Model, msg: Msg) -> #(Model, effect.Effect(Msg)) {
  let draft = model.draft
  case msg {
    Navigate(page) -> #(
      Model(
        ..model,
        page: page,
        room_select: select.init(),
        feedback: ui.init(),
      ),
      effect.cancel_scope("gallery-controls"),
    )
    ShowTab(tab) -> #(
      Model(..model, tab: tab, room_select: select.init()),
      effect.focus(tabs.trigger_id("preview", tab_id(tab))),
    )
    Edit(field, value) -> {
      let draft = case field {
        Name -> Draft(..draft, name: value)
        Notes -> Draft(..draft, notes: value)
        Guests -> Draft(..draft, guests: value)
        Pin -> Draft(..draft, pin: value)
      }
      #(Model(..model, draft: draft), effect.none())
    }
    RoomEvent(event) -> {
      let config = room_config(draft.room)
      let event = wrap_room_move(model.room_select, config, event)
      let #(control, intent, fx) =
        select.update(model.room_select, event, config)
      let draft = case intent {
        select.Selected("main") -> Draft(..draft, room: MainRoom)
        select.Selected("studio") -> Draft(..draft, room: Studio)
        _ -> draft
      }
      #(
        Model(..model, room_select: control, draft: draft),
        effect.scope("gallery-controls", effect.map(fx, RoomEvent)),
      )
    }
    ChooseFormat(format) -> #(
      Model(..model, draft: Draft(..draft, format: format)),
      effect.focus(part.item_id("format", format_id(format))),
    )
    Caption(captions) -> #(
      Model(..model, draft: Draft(..draft, captions: captions)),
      effect.none(),
    )
    Remind(reminder) -> #(
      Model(..model, draft: Draft(..draft, reminder: reminder)),
      effect.none(),
    )
    Zoom(zoom) -> #(
      Model(..model, draft: Draft(..draft, zoom: zoom)),
      effect.none(),
    )
    Reset -> #(
      Model(
        ..model,
        draft: defaults(),
        room_select: select.init(),
        show_errors: False,
      ),
      effect.cancel_scope("gallery-controls"),
    )
    Apply ->
      case snapshot(draft) {
        Ok(_) ->
          notify(
            Model(
              ..model,
              page: Workbench,
              tab: Plan,
              room_select: select.init(),
              show_errors: False,
            ),
            Notice("设置已应用", "工作台已同步当前评审的设置。", alert.Success),
          )
        Error(_) -> #(Model(..model, show_errors: True), effect.none())
      }
    StartPreview ->
      case model.job, snapshot(draft) {
        Running(_, _), _ -> #(model, effect.none())
        _, Ok(preview) -> #(
          Model(..model, show_errors: False, job: Running(preview, 0)),
          next_preview_tick(),
        )
        _, Error(_) -> #(Model(..model, show_errors: True), effect.none())
      }
    AdvancePreview ->
      case model.job {
        Running(preview, phase) if phase < 7 -> #(
          Model(..model, job: Running(preview, phase + 1)),
          next_preview_tick(),
        )
        Running(preview, _) ->
          notify(
            Model(..model, job: Done(preview), history: [
              preview,
              ..model.history
            ]),
            Notice("预览已生成", "可在预览记录中查看或保存摘要。", alert.Success),
          )
        _ -> #(model, effect.none())
      }
    CancelPreview ->
      case model.job {
        Running(_, _) -> #(
          Model(..model, job: Idle),
          effect.cancel("gallery-preview"),
        )
        _ -> #(model, effect.none())
      }
    FeedbackEvent(event) -> {
      let #(feedback, _, fx) = ui.update(model.feedback, event, fn(_) { None })
      #(
        Model(..model, feedback: feedback),
        effect.scope("gallery-controls", effect.map(fx, FeedbackEvent)),
      )
    }
    ExampleNotice ->
      notify(model, Notice("通知已送达", "这条通知会自动消失，也可以手动关闭。", alert.Info))
    DismissNotice -> #(
      Model(..model, notice: None),
      effect.cancel("gallery-notice"),
    )
    Copy ->
      case snapshot(draft) {
        Ok(preview) -> #(
          model,
          effect.write_clipboard(summary(preview), Copied),
        )
        Error(error) -> notify(model, Notice("无法复制摘要", error, alert.Warning))
      }
    Copied(Ok(_)) ->
      notify(model, Notice("摘要已复制", "可以将文本粘贴到评审邀请或聊天窗口。", alert.Success))
    Copied(Error(_)) ->
      notify(model, Notice("无法访问剪贴板", "请确认桌面剪贴板可用后重试。", alert.Destructive))
    Save(preview) -> #(
      model,
      effect.write_file("review/preview.txt", summary(preview), Saved),
    )
    Saved(Ok(_)) ->
      notify(
        model,
        Notice("摘要已保存", "文件位于应用数据目录的 review/preview.txt。", alert.Success),
      )
    Saved(Error(_)) ->
      notify(model, Notice("无法保存摘要", "请检查应用数据目录是否可写后重试。", alert.Destructive))
  }
}

pub fn tab_id(tab: Tab) -> String {
  case tab {
    Plan -> "plan"
    History -> "history"
  }
}

pub fn format_id(format: Format) -> String {
  case format {
    InPerson -> "room"
    Remote -> "remote"
  }
}

fn next_preview_tick() -> effect.Effect(Msg) {
  effect.named("gallery-preview", effect.after(140, AdvancePreview))
}

fn notify(model: Model, notice: Notice) -> #(Model, effect.Effect(Msg)) {
  #(
    Model(..model, notice: Some(notice)),
    effect.named("gallery-notice", effect.after(5000, DismissNotice)),
  )
}

pub fn room_config(room: Room) -> select.Config {
  let items =
    collection.from_items([
      collection.Item("main", room_name(MainRoom), False),
      collection.Item("studio", room_name(Studio), False),
      collection.Item("archive", room_name(Archive), True),
    ])
  let selected = case room {
    MainRoom -> "main"
    Studio -> "studio"
    Archive -> "archive"
  }
  select.config("review-room", items, Some(selected))
}

// The gallery cycles past disabled rooms; select normally stops at either end.
fn wrap_room_move(
  control: select.State,
  config: select.Config,
  event: select.Event,
) -> select.Event {
  let current = case select.is_open(control) {
    True -> select.highlighted(control)
    False -> config.selected
  }
  case event {
    select.Navigate(navigation.Next) ->
      case
        current == navigation.move(config.items, None, navigation.Last, False)
      {
        True -> select.Navigate(navigation.First)
        False -> event
      }
    select.Navigate(navigation.Previous) ->
      case
        current == navigation.move(config.items, None, navigation.First, False)
      {
        True -> select.Navigate(navigation.Last)
        False -> event
      }
    _ -> event
  }
}

pub fn room_name(room: Room) -> String {
  case room {
    MainRoom -> "主会议室"
    Studio -> "设计工坊"
    Archive -> "档案室（不可用）"
  }
}

pub fn format_name(format: Format) -> String {
  case format {
    InPerson -> "现场评审"
    Remote -> "远程评审"
  }
}

pub fn guest_count(draft: Draft) -> Result(Int, Nil) {
  case int.parse(draft.guests) {
    Ok(count) if count >= 1 && count <= 24 -> Ok(count)
    _ -> Error(Nil)
  }
}

pub fn missing_name(draft: Draft) -> Bool {
  string.trim(draft.name) == ""
}

pub fn missing_pin(draft: Draft) -> Bool {
  draft.format == Remote && string.length(string.trim(draft.pin)) < 4
}

pub fn snapshot(draft: Draft) -> Result(Snapshot, String) {
  case missing_name(draft), guest_count(draft), missing_pin(draft) {
    True, _, _ -> Error("请填写评审名称。")
    _, Error(_), _ -> Error("参与人数须为 1 到 24 的整数。")
    _, _, True -> Error("远程评审的访问口令至少需要 4 个字符。")
    False, Ok(guests), False ->
      Ok(Snapshot(
        string.trim(draft.name),
        string.trim(draft.notes),
        guests,
        draft.room,
        draft.format,
        draft.captions,
        draft.reminder,
        draft.zoom,
      ))
  }
}

pub fn summary(preview: Snapshot) -> String {
  preview.name
  <> "\n"
  <> format_name(preview.format)
  <> " · "
  <> room_name(preview.room)
  <> "\n"
  <> "参与人数："
  <> int.to_string(preview.guests)
  <> "\n"
  <> "显示比例："
  <> int.to_string(preview.zoom)
  <> "%\n"
  <> "字幕："
  <> on_off(preview.captions)
  <> "\n"
  <> "显示提醒："
  <> on_off(preview.reminder)
  <> "\n"
  <> "备注："
  <> preview.notes
}

pub fn on_off(value: Bool) -> String {
  case value {
    True -> "开启"
    False -> "关闭"
  }
}

pub fn page_title(page: Page) -> String {
  case page {
    Workbench -> "评审工作台"
    Forms -> "输入与选择"
    Layout -> "布局与容器"
    Media -> "文字与媒体"
    Feedback -> "反馈与状态"
  }
}

pub fn page_key(page: Page) -> Int {
  case page {
    Workbench -> 0
    Forms -> 1
    Layout -> 2
    Media -> 3
    Feedback -> 4
  }
}
