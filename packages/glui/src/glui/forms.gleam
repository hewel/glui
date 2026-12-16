//// Controlled lookup editors and styled form fields.

import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import glui
import glui/components as c
import glui/legacy/disclosure
import glui/overlay/choices
import glui/rows.{type Row, type Rows}
import glui/style as s

/// Present the label and either the field's error or its supporting hint.
/// Pass the same ID to validation and the editor; this sets its invalid state.
pub fn field(
  title: String,
  hint: String,
  editor: glui.Node(msg),
  error: Option(String),
) -> glui.Node(msg) {
  let detail = case error, hint {
    Some(message), _ -> [
      c.text(message)
      |> glui.role("status")
      |> glui.style([s.text_px(13), s.text_token("danger"), s.text_wrap()]),
    ]
    None, "" -> []
    None, hint -> [
      c.text(hint)
      |> glui.style([s.text_px(13), s.text_token("muted"), s.text_wrap()]),
    ]
  }
  c.column([c.label(title), glui.invalid(editor, error != None), ..detail])
  |> glui.style([s.gap(1)])
}

/// Render each row with its stable reconciliation key.
pub fn repeat(
  rows: Rows(value),
  render: fn(Row(value)) -> glui.Node(msg),
) -> glui.Node(msg) {
  glui.keyed_list(
    items: rows.items(rows),
    key: fn(row) { row.key },
    render: render,
  )
  |> glui.style([s.stretch(), s.start(), s.gap(2)])
}

/// Current text, open state, and keyboard cursor of a controlled lookup editor.
pub type Lookup =
  choices.Lookup

/// Start a lookup with the given text. An initially open lookup shows its matches.
pub fn lookup(text: String, open: Bool) -> Lookup {
  choices.lookup(text, open)
}

/// Return the current text, which need not be an allowed option in a ComboBox.
pub fn lookup_text(state: Lookup) -> String {
  state.text
}

/// Hide results and clear their cursor without changing the text.
pub fn close_lookup(state: Lookup) -> Lookup {
  choices.close(state)
}

/// Model transitions for a lookup. `pick` receives a committed enabled choice;
/// `submit` receives Enter when no choice should be committed by the editor.
pub type LookupActions(value, msg) {
  LookupActions(
    change: fn(Lookup) -> msg,
    pick: fn(c.Choice(value)) -> msg,
    submit: msg,
    ignore: msg,
  )
}

/// Render an editable ComboBox. Enter commits the active match, or the first
/// enabled match while open. Remember the chosen value separately from its text.
pub fn combo_box(
  id: String,
  title: String,
  hint: String,
  empty: String,
  state: Lookup,
  options: List(c.Choice(value)),
  actions: LookupActions(value, msg),
  invalid invalid: Bool,
) -> glui.Node(msg) {
  lookup_view(id, title, hint, empty, state, options, actions, invalid, True)
}

/// Render an AutoComplete. Enter commits a suggestion only after arrow navigation
/// activates it; otherwise the caller receives `submit` for the current free text.
pub fn auto_complete(
  id: String,
  title: String,
  hint: String,
  empty: String,
  state: Lookup,
  options: List(c.Choice(value)),
  actions: LookupActions(value, msg),
  invalid invalid: Bool,
) -> glui.Node(msg) {
  lookup_view(id, title, hint, empty, state, options, actions, invalid, False)
}

fn lookup_view(
  id: String,
  title: String,
  hint: String,
  empty: String,
  state: Lookup,
  options: List(c.Choice(value)),
  actions: LookupActions(value, msg),
  invalid: Bool,
  default_to_match: Bool,
) -> glui.Node(msg) {
  let matches = case state.open {
    True -> choices.matching(options, state.text)
    False -> []
  }
  let highlight = case state.active, default_to_match {
    None, True -> choices.step(matches, None, "Home")
    active, _ -> active
  }
  let submit = case choices.enabled(matches, highlight) {
    Some(item) -> actions.pick(item)
    None -> actions.submit
  }
  let editor =
    c.input(
      id,
      title,
      state.text,
      placeholder: hint,
      disabled: False,
      invalid: invalid,
      change: fn(text) { actions.change(lookup(text, True)) },
      submit: submit,
    )
    |> glui.role("combobox")
    |> glui.attr("a11y_expanded", disclosure.expanded(state.open))
    |> glui.on("blur", fn(_) { actions.change(close_lookup(state)) })
    |> glui.listen("key_down", False, fn(key) {
      case choices.lookup_key(state, options, matches, key) {
        Some(#(next, handled)) -> #(actions.change(next), handled)
        None -> #(actions.ignore, False)
      }
    })
  let results = case state.open, matches {
    False, _ -> []
    True, [] -> [
      c.text(empty)
      |> glui.role("status")
      |> glui.style([s.text_token("muted"), s.px(2), s.py(1), s.text_wrap()]),
    ]
    True, [_, ..] -> [
      lookup_options(id, title, matches, highlight, state, actions),
    ]
  }
  c.column([editor, ..results]) |> glui.style([s.gap(1)])
}

fn lookup_options(
  id: String,
  title: String,
  options: List(c.Choice(value)),
  highlight: Option(String),
  state: Lookup,
  actions: LookupActions(value, msg),
) -> glui.Node(msg) {
  // Keep the active choice in the visible group, without moving focus away
  // from the editor (which owns IME and caret movement).
  let page = option_page(options, highlight, 0) * 4
  let visible = options |> list.drop(page) |> list.take(4)
  let count = list.length(options)
  let more = case count > 4 {
    True -> [
      c.row([
        c.compact_button(
          id <> "-previous",
          "‹",
          c.Quiet,
          page == 0,
          lookup_page(options, state, page - 4, actions),
        )
          |> glui.tab_index(-1),
        c.text(
          int.to_string(page + 1)
          <> "–"
          <> int.to_string(int.min(count, page + 4))
          <> " / "
          <> int.to_string(count),
        )
          |> glui.role("status")
          |> glui.style([
            s.text_px(12),
            s.text_token("muted"),
            s.grow(),
            s.align_center(),
          ]),
        c.compact_button(
          id <> "-next",
          "›",
          c.Quiet,
          page + 4 >= count,
          lookup_page(options, state, page + 4, actions),
        )
          |> glui.tab_index(-1),
      ])
      |> glui.style([s.gap(1)]),
    ]
    False -> []
  }
  let buttons =
    list.map(visible, fn(item) {
      c.compact_button(
        id <> "-" <> item.id,
        item.label,
        c.Quiet,
        item.disabled,
        actions.pick(item),
      )
      |> glui.role("option")
      |> glui.tab_index(-1)
      |> glui.selected(highlight == Some(item.id))
      |> glui.style([
        s.align_left(),
        s.truncate(),
        s.selected([
          s.bg_token("selected_surface"),
          s.text_token("selected_ink"),
          s.weight(600),
        ]),
      ])
    })
  c.column(list.append(buttons, more))
  |> glui.role("listbox")
  |> glui.tab_index(-1)
  |> glui.label(title)
  |> glui.style([
    s.bg_token("elevated"),
    s.border_px_token(1, "border_subtle"),
    s.shadow_sm(),
    s.rounded_px(10),
    s.p(1),
    s.gap(1),
  ])
}

fn lookup_page(
  options: List(c.Choice(value)),
  state: Lookup,
  start: Int,
  actions: LookupActions(value, msg),
) -> msg {
  case options |> list.drop(int.max(0, start)) |> list.first {
    Ok(item) -> actions.change(choices.Lookup(..state, active: Some(item.id)))
    Error(_) -> actions.ignore
  }
}

fn option_page(
  options: List(c.Choice(value)),
  active: Option(String),
  index: Int,
) -> Int {
  case options {
    [] -> 0
    [item, ..rest] ->
      case active == Some(item.id) {
        True -> index / 4
        False -> option_page(rest, active, index + 1)
      }
  }
}
