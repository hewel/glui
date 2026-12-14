import gallery/state.{
  type Draft, type Model, type Msg, Apply, Archive, Caption, ChooseFormat,
  ChooseRoom, Edit, Guests, InPerson, MainRoom, Name, Notes, Pin, Remind, Remote,
  Reset, Studio,
}
import gleam/list
import gleam/option.{type Option, None, Some}
import lusx
import lusx/style as s
import ui
import ui/components as c

pub fn muted(value: String) -> ui.Node(msg) {
  c.text(value)
  |> lusx.inline([s.text_px(13), s.text_token("muted"), s.text_wrap()])
}

pub fn field(
  title: String,
  hint: String,
  editor: ui.Node(msg),
  error: Option(String),
) -> ui.Node(msg) {
  let detail = case error {
    Some(message) ->
      c.text(message)
      |> lusx.inline([s.text_px(13), s.text_token("danger"), s.text_wrap()])
    None -> muted(hint)
  }
  c.column([c.label(title), editor, detail]) |> lusx.inline([s.gap(1)])
}

pub fn name(draft: Draft, show_errors: Bool, submit: Msg) -> ui.Node(Msg) {
  let invalid = show_errors && state.missing_name(draft)
  field(
    "评审名称",
    "名称将显示在预览和导出的摘要中。",
    c.input(
      "review-name",
      "评审名称",
      draft.name,
      placeholder: "例如：产品设计评审",
      disabled: False,
      invalid: invalid,
      change: fn(value) { Edit(Name, value) },
      submit: submit,
    ),
    case invalid {
      True -> Some("请输入评审名称。")
      False -> None
    },
  )
}

pub fn room(draft: Draft) -> ui.Node(Msg) {
  field(
    "会议地点",
    "按方向键浏览选项，按 Enter 确认。",
    c.select(
      "review-room",
      "会议地点",
      [
        c.Choice("main", MainRoom, state.room_name(MainRoom), False),
        c.Choice("studio", Studio, state.room_name(Studio), False),
        c.Choice("archive", Archive, state.room_name(Archive), True),
      ],
      draft.room,
      False,
      ChooseRoom,
    )
      |> lusx.inline([s.margin_sides(0, 0, 4, 0)]),
    None,
  )
}

pub fn preferences(draft: Draft) -> ui.Node(Msg) {
  c.row([
    c.checkbox("review-caption", "包含字幕", draft.captions, False, Caption),
    c.switch("review-reminder", "显示提醒", draft.reminder, False, Remind),
  ])
  |> ui.attr("role", "group")
  |> ui.label("预览选项")
  |> lusx.inline([s.wrap()])
}

fn format(draft: Draft) -> ui.Node(Msg) {
  let choices = [#("format-room", InPerson), #("format-remote", Remote)]
  let buttons =
    list.map(choices, fn(choice) {
      c.radio(
        choice.0,
        state.format_name(choice.1),
        draft.format == choice.1,
        False,
        ChooseFormat(choice.1, choice.0),
      )
      |> ui.attr("tab_index", case draft.format == choice.1 {
        True -> "0"
        False -> "-1"
      })
      |> ui.listen("key_down", False, fn(key) {
        case key {
          "ArrowLeft" | "ArrowRight" | "ArrowUp" | "ArrowDown" ->
            case draft.format {
              InPerson -> #(ChooseFormat(Remote, "format-remote"), True)
              Remote -> #(ChooseFormat(InPerson, "format-room"), True)
            }
          _ -> #(ChooseFormat(draft.format, ""), False)
        }
      })
    })
  c.column([
    c.label("评审方式"),
    c.row(buttons)
      |> ui.attr("role", "radiogroup")
      |> ui.label("评审方式")
      |> lusx.inline([s.wrap()]),
  ])
  |> lusx.inline([s.gap(1)])
}

fn details(model: Model) -> ui.Node(Msg) {
  let draft = model.draft
  let guests_invalid = case state.guest_count(draft) {
    Error(_) -> model.show_errors
    Ok(_) -> False
  }
  let pin_invalid = model.show_errors && state.missing_pin(draft)
  c.card([
    c.heading("参与者与访问", 2),
    format(draft),
    field(
      "参与人数",
      "1 到 24 人。方向键可将人数加减 1。",
      c.number_input(
        "review-guests",
        "参与人数",
        draft.guests,
        placeholder: "6",
        disabled: False,
        invalid: guests_invalid,
        change: fn(value) { Edit(Guests, value) },
        submit: Apply,
      ),
      case guests_invalid {
        True -> Some("参与人数须为 1 到 24 的整数。")
        False -> None
      },
    ),
    field(
      "访问口令",
      case draft.format {
        Remote -> "请设置至少 4 个字符。预览和导出不会包含口令。"
        InPerson -> "切换到远程评审后可设置口令。"
      },
      c.password_input(
        "review-pin",
        "访问口令",
        draft.pin,
        placeholder: "输入访问口令",
        disabled: draft.format == InPerson,
        invalid: pin_invalid,
        change: fn(value) { Edit(Pin, value) },
        submit: Apply,
      ),
      case pin_invalid {
        True -> Some("远程评审的访问口令至少需要 4 个字符。")
        False -> None
      },
    ),
    c.divider(),
    preferences(draft),
  ])
  |> lusx.inline([s.gap(4)])
}

fn agenda(model: Model) -> ui.Node(Msg) {
  c.card([
    c.heading("基本信息", 2),
    name(model.draft, model.show_errors, Apply),
    room(model.draft),
    field(
      "议程备注",
      "支持多行。Enter 换行，Tab 移到下一个控件。",
      c.textarea(
        "review-notes",
        "议程备注",
        model.draft.notes,
        placeholder: "为参与者说明本次讨论的重点",
        disabled: False,
        invalid: False,
        change: fn(value) { Edit(Notes, value) },
        submit: Apply,
      ),
      None,
    ),
  ])
  |> lusx.inline([s.gap(4)])
}

pub fn view(model: Model) -> ui.Node(Msg) {
  c.column([
    c.grid(2, [agenda(model), details(model)])
      |> lusx.inline([s.gap(5), s.at_max_width(860, [s.grid(1)])]),
    c.button_group("设置操作", [
      c.button("forms-apply", "应用到工作台", c.Primary, False, Apply),
      c.button("forms-reset", "恢复默认设置", c.Secondary, False, Reset),
    ]),
  ])
  |> lusx.inline([s.gap(5)])
}
