import gleam/int
import gleam/option.{None, Some}
import glui
import glui/headless/collection.{Item}
import glui/headless/slider as range
import glui/headless/toggle_group as group
import glui/style as s
import glui/validation
import glui_shadcn/checkbox
import glui_shadcn/field
import glui_shadcn/input
import glui_shadcn/label
import glui_shadcn/layout.{column, grid, row}
import glui_shadcn/radio_group as radio
import glui_shadcn/slider
import glui_shadcn/switch
import glui_shadcn/textarea
import glui_shadcn/toggle
import glui_shadcn/toggle_group
import glui_shadcn/tokens as t
import glui_shadcn/typography.{heading, muted, small}

pub type Model {
  Model(
    name: String,
    password: String,
    count: String,
    notes: String,
    lines: Bool,
    numbers: Bool,
    card: glui.CheckState,
    wrap: Bool,
    density: String,
    opacity: Int,
    bold: Bool,
    alignment: group.Selection,
    formats: group.Selection,
  )
}

pub fn init() {
  Model(
    "Example",
    "",
    "4",
    "",
    False,
    True,
    glui.Unchecked,
    True,
    "default",
    60,
    False,
    group.Single(Some("left")),
    group.Multiple(["bold"]),
  )
}

pub type Msg {
  Name(String)
  Password(String)
  Count(String)
  Notes(String)
  All(glui.CheckState)
  Lines(Bool)
  Numbers(Bool)
  Card(glui.CheckState)
  Wrap(Bool)
  Density(String)
  Opacity(Int)
  Bold(Bool)
  Alignment(group.Selection)
  Formats(group.Selection)
}

pub fn update(m: Model, msg: Msg) {
  case msg {
    Name(name) -> Model(..m, name:)
    Password(password) -> Model(..m, password:)
    Count(count) -> Model(..m, count:)
    Notes(notes) -> Model(..m, notes:)
    All(value) ->
      Model(..m, lines: value == glui.Checked, numbers: value == glui.Checked)
    Lines(lines) -> Model(..m, lines:)
    Numbers(numbers) -> Model(..m, numbers:)
    Card(card) -> Model(..m, card:)
    Wrap(wrap) -> Model(..m, wrap:)
    Density(density) -> Model(..m, density:)
    Opacity(opacity) -> Model(..m, opacity:)
    Bold(bold) -> Model(..m, bold:)
    Alignment(alignment) -> Model(..m, alignment:)
    Formats(formats) -> Model(..m, formats:)
  }
}

fn editors(m: Model) {
  let error = validation.required(m.name, "Enter a display name.")
  let number =
    input.Config(
      ..input.config("count", "Columns", m.count, Count),
      mode: input.Number,
      min: Some(1),
      max: Some(12),
      step: Some(1),
    )
  field.group([
    heading(3, "Fields"),
    field.field(
      "name",
      "Display name",
      Some("Shown beside your avatar."),
      error,
      True,
      input.input_with(
        input.Config(
          ..input.config("name", "Display name", m.name, Name),
          invalid: error != None,
        ),
        input.styles(),
      ),
    ),
    field.field(
      "password",
      "Password",
      None,
      None,
      False,
      input.password("password", "Password", m.password, Password),
    ),
    field.field(
      "count",
      "Columns",
      Some("Choose 1 to 12 columns."),
      case int.parse(m.count) {
        Ok(n) if n >= 1 && n <= 12 -> None
        _ -> Some("Enter a whole number from 1 to 12.")
      },
      True,
      input.input_with(number, input.styles()),
    ),
    field.field(
      "notes",
      "Notes",
      None,
      None,
      False,
      textarea.textarea("notes", "Notes", m.notes, Notes),
    ),
  ])
}

fn choices(m: Model) {
  let #(checked, summary) = case m.lines, m.numbers {
    True, True -> #(glui.Checked, "2 selected")
    False, False -> #(glui.Unchecked, "0 selected")
    _, _ -> #(glui.Mixed, "1 selected")
  }
  column([
    heading(3, "Checkboxes"),
    row([
      checkbox.checkbox_state("check-all", "Select all", checked, False, All),
      muted(summary),
    ])
      |> glui.style([s.gap(4)]),
    row([
      checkbox.checkbox("lines", "Grid lines", m.lines, False, Lines),
      checkbox.checkbox("numbers", "Row numbers", m.numbers, False, Numbers),
    ])
      |> glui.style([s.wrap(), s.gap(4)]),
    checkbox.checkbox_content(
      "highlight",
      m.card,
      False,
      Card,
      [
        column([
          small("Highlight selection"),
          muted("Tint the active row and column."),
        ])
        |> glui.style([s.gap(1)]),
      ],
      checkbox.Styles(..checkbox.styles(), root: [
        t.border(t.Border),
        t.rounded(t.RadiusLg),
        s.p(4),
        s.gap(3),
      ]),
    ),
    switch.switch("wrap", "Wrap long lines", m.wrap, False, Wrap),
    heading(3, "Radio group"),
    radio.radio_group(
      "density",
      "Row density",
      [
        radio.Item(
          "default",
          40,
          "Default",
          Some("40 px rows with room for labels."),
          False,
        ),
        radio.Item(
          "compact",
          32,
          "Compact",
          Some("32 px rows for dense tables."),
          False,
        ),
      ],
      Some(m.density),
      False,
      Density,
    ),
    label.label("Opacity: " <> int.to_string(m.opacity) <> "%"),
    slider.slider(
      "opacity",
      "Opacity",
      range.range(0, 100, 5),
      m.opacity,
      240,
      False,
      Opacity,
    ),
  ])
  |> glui.style([s.gap(3)])
}

pub fn view(m: Model) {
  column([
    grid(2, [editors(m), choices(m)])
      |> glui.style([s.gap(8), s.at_max_width(880, [s.grid(1)])]),
    heading(3, "Toggles"),
    row([
      toggle.toggle("bold", "Bold", m.bold, False, Bold),
      toggle_group.toggle_group(
        "alignment",
        "Alignment",
        [
          Item("left", "Left", False),
          Item("center", "Center", False),
          Item("right", "Right", False),
        ],
        m.alignment,
        False,
        toggle.Outline,
        t.Sm,
        False,
        Alignment,
      ),
      toggle_group.toggle_group(
        "format",
        "Formatting",
        [
          Item("bold", "Bold", False),
          Item("italic", "Italic", False),
          Item("underline", "Underline", False),
        ],
        m.formats,
        True,
        toggle.Default,
        t.Sm,
        False,
        Formats,
      ),
    ])
      |> glui.style([s.gap(5), s.wrap()]),
  ])
  |> glui.style([s.gap(5)])
}
