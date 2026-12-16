import gleam/int
import gleam/list
import gleam/option.{Some}
import gleam/string
import glui
import glui/effect.{type Effect}
import glui/markdown
import glui/style as s
import glui/subscription
import glui_shadcn/button
import glui_shadcn/layout
import glui_shadcn/markdown as render
import glui_shadcn/scroll_area
import glui_shadcn/textarea
import glui_shadcn/theme
import glui_shadcn/tokens as t
import glui_shadcn/typography

pub const window = #("Glui · Editor", 1120, 740)

pub const permissions = ["filesystem"]

const file = "Notes.md"

type Status {
  Loading
  Ready
  Saving
  ReadFailed
  WriteFailed
  ConfirmReload
}

pub opaque type Model {
  Model(
    text: String,
    saved: String,
    status: Status,
    dark: Bool,
    split: Bool,
    revision: Int,
    preview: List(Line),
  )
}

pub type Msg {
  Loaded(Result(String, effect.Error))
  Edit(String)
  Parsed(Int, Result(markdown.Document, markdown.ParseError))
  Save
  Saved(String, Result(Nil, effect.Error))
  Reload
  Split(Bool)
  Theme
}

pub fn init() -> #(Model, Effect(Msg)) {
  #(Model("", "", Loading, False, True, 0, []), effect.read_file(file, Loaded))
}

pub fn subscriptions(_model: Model) -> subscription.Subscription(Msg) {
  subscription.batch([
    subscription.key("Ctrl+s", Save),
    subscription.close(Save),
  ])
}

fn parse(model: Model) -> Effect(Msg) {
  let revision = model.revision
  effect.named(
    "editor-preview",
    markdown.parse(model.text, fn(result) { Parsed(revision, result) }),
  )
}

fn open(model: Model, text: String) -> #(Model, Effect(Msg)) {
  let next =
    Model(
      ..model,
      text: text,
      saved: text,
      status: Ready,
      revision: model.revision + 1,
    )
  #(next, effect.batch([parse(next), focus(model.split)]))
}

fn focus(split: Bool) -> Effect(Msg) {
  case split {
    True -> effect.focus("editor-body")
    False -> effect.focus("editor-preview")
  }
}

pub fn update(model: Model, msg: Msg) -> #(Model, Effect(Msg)) {
  case msg {
    Loaded(Ok(text)) -> open(model, text)
    Loaded(Error(effect.NotFound)) -> open(model, "")
    Loaded(Error(_)) -> #(Model(..model, status: ReadFailed), effect.none())
    Edit(text) -> {
      let status = case model.status {
        Saving -> Saving
        _ -> Ready
      }
      let next =
        Model(..model, text: text, status: status, revision: model.revision + 1)
      #(next, parse(next))
    }
    Parsed(revision, _) if revision != model.revision -> #(model, effect.none())
    Parsed(_, result) -> {
      let lines = case result {
        Ok(markdown.Document([])) -> [
          line("Type Markdown to see a live preview."),
        ]
        Ok(document) ->
          render.view(document)
          |> flatten(line(""), [])
          |> list.reverse
          |> list.index_map(fn(item, index) { Line(..item, index: index) })
        Error(_) -> [
          line("Preview unavailable. Try a shorter or less deeply nested note."),
        ]
      }
      #(Model(..model, preview: lines), effect.none())
    }
    Save
      if model.status == Loading
      || model.status == Saving
      || model.text == model.saved
    -> #(model, effect.none())
    Save -> {
      let text = model.text
      #(
        Model(..model, status: Saving),
        effect.write_file(file, text, fn(result) { Saved(text, result) }),
      )
    }
    Saved(text, Ok(_)) -> #(
      Model(..model, saved: text, status: Ready),
      effect.none(),
    )
    Saved(_, Error(_)) -> #(Model(..model, status: WriteFailed), effect.none())
    Reload if model.status == Saving || model.status == Loading -> #(
      model,
      effect.none(),
    )
    Reload if model.text != model.saved && model.status != ConfirmReload -> #(
      Model(..model, status: ConfirmReload),
      effect.none(),
    )
    Reload -> #(Model(..model, status: Loading), effect.read_file(file, Loaded))
    Split(split) -> #(Model(..model, split: split), focus(split))
    Theme -> #(Model(..model, dark: !model.dark), focus(model.split))
  }
}

// Project the renderer's selectable runs into keyed lines. Dynamic Markdown
// changes the list data, never the template containing the native editor.
type Line {
  Line(
    index: Int,
    text: String,
    spans: String,
    font: String,
    styles: List(s.Style),
    marker: String,
    level: String,
  )
}

fn line(text: String) -> Line {
  Line(0, text, "", "", [], "", "")
}

fn flatten(node: glui.Node(Msg), run: Line, acc: List(Line)) -> List(Line) {
  case node {
    glui.Styled(child, styles) ->
      flatten(child, Line(..run, styles: list.append(styles, run.styles)), acc)
    glui.Decorated(child, glui.Attribute(key, value)) -> {
      let next = case key {
        "spans" -> Line(..run, spans: value)
        "font" -> Line(..run, font: value)
        "a11y_level" -> Line(..run, level: value)
        "role" if value == "separator" ->
          Line(..run, styles: [s.h_px(1), t.bg(t.Border)])
        _ -> run
      }
      flatten(child, next, acc)
    }
    glui.Text(text) -> [Line(..run, text: text), ..acc]
    glui.Row([]) -> [run, ..acc]
    glui.Row([first, second]) -> {
      let base = Line(..run, styles: [])
      case flatten(first, base, []) {
        [Line(text: marker, spans: "", ..)] ->
          flatten(second, Line(..base, marker: marker), acc)
        lines -> flatten(second, base, list.append(lines, acc))
      }
    }
    glui.Row(children) | glui.Column(children) -> {
      let base = Line(..run, styles: [])
      case children {
        [] -> acc
        [first, ..rest] ->
          list.fold(rest, flatten(first, base, acc), fn(lines, child) {
            flatten(child, Line(..base, marker: ""), lines)
          })
      }
    }
    _ -> acc
  }
}

fn preview_line(item: Line) -> glui.Node(Msg) {
  layout.row([
    case item.marker {
      "" -> glui.column([])
      _ -> typography.muted(item.marker)
    },
    glui.text(item.text)
      |> glui.attr("spans", item.spans)
      |> glui.attr("font", item.font)
      |> glui.selectable(True)
      |> glui.style(item.styles)
      |> glui.style([s.grow(), s.shrink(), s.min_w(0), s.text_wrap()]),
  ])
  |> glui.role(case item.level {
    "" -> "group"
    _ -> "heading"
  })
  |> glui.style([s.items_start(), s.gap(2), s.w_percent(100)])
}

fn counts(text: String) -> String {
  let words =
    text
    |> string.replace("\n", " ")
    |> string.replace("\t", " ")
    |> string.split(" ")
    |> list.count(fn(word) { word != "" })
  let characters = string.length(text)
  int.to_string(words)
  <> case words {
    1 -> " word · "
    _ -> " words · "
  }
  <> int.to_string(characters)
  <> case characters {
    1 -> " character"
    _ -> " characters"
  }
}

// The compiler requires a literal placeholder. Use the textarea's configuration
// and chrome, binding its input directly so a theme change never replaces it.
fn textarea_styles(config: textarea.Config(Msg)) -> List(s.Style) {
  let assert glui.Styled(_, styles) =
    textarea.textarea_with(config, textarea.styles())
  styles
}

fn body(config: textarea.Config(Msg)) -> glui.Node(Msg) {
  glui.input(
    config.value,
    placeholder: config.placeholder,
    on_change: config.on_change,
    submit: Save,
  )
  |> glui.id(config.id)
  |> glui.role("textbox")
  |> glui.label(config.label)
  |> glui.mode("multiline")
  |> glui.disabled(config.disabled)
  |> glui.style(textarea_styles(config))
  |> glui.style([
    s.grow(),
    s.shrink(),
    s.p(4),
    s.text_px(16),
    s.line_height(150),
  ])
}

fn mode_button(
  id: String,
  title: String,
  split: Bool,
  current: Bool,
) -> glui.Node(Msg) {
  button.ghost(title, Split(split))
  |> glui.id(id)
  |> glui.role("button")
  |> glui.selected(current == split)
  |> glui.style([s.selected([t.bg(t.Secondary), s.weight(600)])])
}

pub fn view(model: Model) -> glui.Node(Msg) {
  let dirty = model.text != model.saved || model.status == Saving
  let busy = model.status == Loading || model.status == Saving
  layout.column([
    layout.row([
      typography.small(file) |> glui.style([s.weight(600)]),
      glui.text(case model.status {
        Loading -> "Loading…"
        Saving -> "Saving…"
        ReadFailed -> "Could not open file. Retry reload."
        WriteFailed -> "Save failed. Try again."
        _ ->
          case dirty {
            True -> "Unsaved"
            False -> "Saved"
          }
      })
        |> glui.role("status")
        |> glui.style([
          s.text_px(12),
          s.px(2),
          s.py(1),
          s.rounded_px(12),
          t.bg(case dirty {
            True -> t.WarningSurface
            False -> t.Secondary
          }),
        ]),
      button.button("Save  Ctrl+S", Save)
        |> glui.id("editor-save")
        |> glui.disabled(!dirty || busy),
      button.ghost(
        case model.status {
          ConfirmReload -> "Discard and reload"
          _ -> "Reload"
        },
        Reload,
      )
        |> glui.id("editor-reload")
        |> glui.disabled(busy),
      layout.spacer(),
      typography.muted(counts(model.text)) |> glui.style([s.tabular_nums()]),
      layout.row([
        mode_button("editor-split", "Split", True, model.split),
        mode_button("editor-preview-only", "Preview", False, model.split),
      ])
        |> glui.role("group")
        |> glui.label("Editor view")
        |> glui.style([t.border(t.Border), s.rounded_px(8)]),
      button.outline(
        case model.dark {
          True -> "Light mode"
          False -> "Dark mode"
        },
        Theme,
      )
        |> glui.id("editor-theme"),
    ])
      |> glui.style([s.wrap(), s.gap(2), s.w_percent(100)]),
    glui.row([
      case model.split {
        True ->
          layout.column([
            typography.small("Markdown"),
            body(textarea.Config(
              id: "editor-body",
              label: "Markdown",
              value: model.text,
              placeholder: "Write a note…",
              rows: 3,
              min_height: 64,
              disabled: model.status == Loading || model.status == ReadFailed,
              invalid: False,
              on_change: Edit,
              on_submit: Some(Save),
            )),
          ])
          |> glui.style([s.grow(), s.basis_px(0), s.min_w(0), s.gap(3)])
        False -> glui.column([]) |> glui.style([s.w_px(0)])
      },
      layout.column([
        typography.small("Preview"),
        scroll_area.scroll_area("editor-preview", [
          glui.keyed_list(
            items: model.preview,
            key: fn(item) { item.index },
            render: preview_line,
          )
          |> glui.style([s.gap(3), s.stretch(), s.w_percent(100)]),
        ])
          |> glui.role("region")
          |> glui.label("Markdown preview")
          |> glui.tab_index(0)
          |> glui.style([
            s.grow(),
            s.basis_px(0),
            s.min_h(0),
            s.p(4),
            t.focus_visible(),
          ]),
      ])
        |> glui.style([s.grow(), s.basis_px(0), s.min_w(0), s.gap(3)]),
    ])
      |> glui.style([s.grow(), s.min_h(0), s.stretch(), s.gap(4)]),
  ])
  |> glui.prevent_close(dirty)
  |> glui.style([
    s.p(5),
    s.gap(5),
    s.h_percent(100),
    s.w_percent(100),
    t.bg(t.Background),
    t.text(t.Foreground),
  ])
  |> glui.style(case model.dark {
    True -> [theme.dark(), ..theme.apply_palette(theme.neutral_dark())]
    False -> [theme.light(), ..theme.apply_palette(theme.neutral_light())]
  })
}
