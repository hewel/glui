import gallery/state.{
  type Draft, type Model, type Msg, Apply, Caption, ChooseFormat, Edit, Guests,
  InPerson, Name, Notes, Pin, Remind, Remote, Reset, RoomEvent,
}
import gleam/list
import gleam/option.{None, Some}
import glui
import glui/headless/collection
import glui/headless/select as room_select
import glui/style as s
import glui_shadcn/button
import glui_shadcn/card.{card}
import glui_shadcn/checkbox
import glui_shadcn/field
import glui_shadcn/input
import glui_shadcn/layout.{column, grid, row}
import glui_shadcn/radio_group
import glui_shadcn/select
import glui_shadcn/separator.{separator}
import glui_shadcn/switch
import glui_shadcn/textarea
import glui_shadcn/tokens
import glui_shadcn/typography.{heading}

pub fn action(
  id: String,
  text: String,
  variant: button.Variant,
  disabled: Bool,
  msg: Msg,
) -> glui.Node(Msg) {
  button.button_with(
    button.Config(id, variant, button.DefaultSize(tokens.Md), disabled, msg, [
      glui.text(text),
    ]),
    button.styles(),
  )
}

pub fn link(id: String, text: String, msg: Msg) -> glui.Node(Msg) {
  action(id, text, button.Link, False, msg)
  |> glui.role("link")
  |> glui.style([s.start()])
}

fn editor(
  config: input.Config(Msg),
  hint: String,
  error: String,
) -> glui.Node(Msg) {
  let #(description, message) = case config.invalid {
    True -> #(None, Some(error))
    False -> #(Some(hint), None)
  }
  field.field(
    config.id,
    config.label,
    description,
    message,
    False,
    input.input_with(config, input.styles()),
  )
}

pub fn name(draft: Draft, show_errors: Bool, submit: Msg) -> glui.Node(Msg) {
  editor(
    input.Config(
      ..input.config("review-name", "评审名称", draft.name, Edit(Name, _)),
      placeholder: "例如：产品设计评审",
      invalid: show_errors && state.missing_name(draft),
      on_submit: Some(submit),
    ),
    "名称将显示在预览和导出的摘要中。",
    "请输入评审名称。",
  )
}

pub fn room(model: Model) -> glui.Node(Msg) {
  let config = state.room_config(model.draft.room)
  let parts = room_select.connect(model.room_select, config, RoomEvent)
  let trigger = select.trigger(parts, "请选择") |> glui.label("会议地点")
  let control =
    field.field(
      config.id,
      "会议地点",
      Some("按方向键浏览选项，按 Enter 确认。"),
      None,
      False,
      trigger,
    )
  column(case room_select.mounted(parts) {
    False -> [control]
    True -> {
      let options =
        list.map(collection.items(config.items), select.item(parts, _))
      [control, select.content(parts, options)]
    }
  })
}

pub fn preferences(draft: Draft) -> glui.Node(Msg) {
  row([
    checkbox.checkbox("review-caption", "包含字幕", draft.captions, False, Caption),
    switch.switch("review-reminder", "显示提醒", draft.reminder, False, Remind),
  ])
  |> glui.role("group")
  |> glui.label("预览选项")
  |> glui.style([s.wrap(), s.gap(3), s.items_center()])
}

fn format(draft: Draft) -> glui.Node(Msg) {
  let items =
    list.map([InPerson, Remote], fn(value) {
      radio_group.item(state.format_id(value), value, state.format_name(value))
    })
  let change = fn(id) {
    let assert Ok(item) = list.find(items, fn(item) { item.id == id })
    ChooseFormat(item.value)
  }
  field.field(
    "format",
    "评审方式",
    None,
    None,
    False,
    radio_group.radio_group_with(
      "format",
      "评审方式",
      items,
      Some(state.format_id(draft.format)),
      False,
      change,
      glui.Horizontal,
      False,
      radio_group.styles(),
    )
      |> glui.style([s.wrap()]),
  )
}

fn details(model: Model) -> glui.Node(Msg) {
  let draft = model.draft
  card([
    heading(2, "参与者与访问"),
    format(draft),
    editor(
      input.Config(
        ..input.config("review-guests", "参与人数", draft.guests, Edit(Guests, _)),
        mode: input.Number,
        placeholder: "6",
        invalid: model.show_errors && state.guest_count(draft) == Error(Nil),
        on_submit: Some(Apply),
      ),
      "1 到 24 人。方向键可将人数加减 1。",
      "参与人数须为 1 到 24 的整数。",
    ),
    editor(
      input.Config(
        ..input.config("review-pin", "访问口令", draft.pin, Edit(Pin, _)),
        mode: input.Password,
        placeholder: "输入访问口令",
        disabled: draft.format == InPerson,
        invalid: model.show_errors && state.missing_pin(draft),
        on_submit: Some(Apply),
      ),
      case draft.format {
        Remote -> "请设置至少 4 个字符。预览和导出不会包含口令。"
        InPerson -> "切换到远程评审后可设置口令。"
      },
      "远程评审的访问口令至少需要 4 个字符。",
    ),
    separator(),
    preferences(draft),
  ])
  |> glui.style([s.gap(4)])
}

fn agenda(model: Model) -> glui.Node(Msg) {
  let notes =
    textarea.Config(
      ..textarea.config("review-notes", "议程备注", model.draft.notes, Edit(
        Notes,
        _,
      )),
      placeholder: "为参与者说明本次讨论的重点",
      on_submit: Some(Apply),
    )
  card([
    heading(2, "基本信息"),
    name(model.draft, model.show_errors, Apply),
    room(model),
    field.field(
      notes.id,
      notes.label,
      Some("支持多行。Enter 换行，Tab 移到下一个控件。"),
      None,
      False,
      textarea.textarea_with(notes, textarea.styles()),
    ),
  ])
  |> glui.style([s.gap(4)])
}

pub fn view(model: Model) -> glui.Node(Msg) {
  column([
    grid(2, [agenda(model), details(model)])
      |> glui.style([s.gap(5), s.at_max_width(860, [s.grid(1)])]),
    button.button_group([
      action("forms-apply", "应用到工作台", button.Default, False, Apply),
      action("forms-reset", "恢复默认设置", button.Secondary, False, Reset),
    ])
      |> glui.label("设置操作"),
  ])
  |> glui.style([s.gap(5)])
}
