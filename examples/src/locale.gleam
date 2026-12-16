import example_messages as messages
import gleam/int
import gleam/option.{type Option, None, Some}
import gleam/string
import glui
import glui/effect
import glui/i18n
import glui/style as s
import glui/subscription
import glui/theme
import glui_shadcn/button
import glui_shadcn/card
import glui_shadcn/checkbox
import glui_shadcn/input
import glui_shadcn/label
import glui_shadcn/layout
import glui_shadcn/typography
import lui_theme

pub const window = #("语言与可访问性 · 评审工作台", 826, 696)

pub type Language {
  Chinese
  English
  Arabic
  System
}

pub type Model {
  Model(
    language: Language,
    system: i18n.Locale,
    system_contrast: Bool,
    contrast: Option(Bool),
    count: Int,
    title: String,
    pin: String,
  )
}

pub type Msg {
  LanguageChanged(Language)
  SystemLocale(i18n.Locale)
  SystemContrast(Bool)
  SetContrast(Bool)
  FollowContrast
  ChangeCount(Int)
  SampleCount
  EditTitle(String)
  EditPin(String)
  ConfirmTitle
  ClearPin
}

pub fn init() -> #(Model, effect.Effect(Msg)) {
  #(Model(Chinese, i18n.en(), False, None, 2, "", ""), effect.none())
}

pub fn subscriptions(_: Model) -> subscription.Subscription(Msg) {
  subscription.batch([
    i18n.system_locale(SystemLocale),
    theme.system_contrast(SystemContrast),
  ])
}

pub fn update(model: Model, message: Msg) -> #(Model, effect.Effect(Msg)) {
  let next = case message {
    LanguageChanged(language) -> Model(..model, language: language)
    SystemLocale(system) -> Model(..model, system: system)
    SystemContrast(system_contrast) ->
      Model(..model, system_contrast: system_contrast)
    SetContrast(contrast) -> Model(..model, contrast: Some(contrast))
    FollowContrast -> Model(..model, contrast: None)
    ChangeCount(delta) ->
      Model(..model, count: int.clamp(model.count + delta, 0, 99_999))
    SampleCount -> Model(..model, count: 12_400)
    EditTitle(title) -> Model(..model, title: title)
    EditPin(pin) -> Model(..model, pin: pin)
    ConfirmTitle -> Model(..model, title: string.trim(model.title))
    ClearPin -> Model(..model, pin: "")
  }
  let command = case message {
    LanguageChanged(language) if language != model.language ->
      effect.focus(language_id(language))
    _ -> effect.none()
  }
  #(next, command)
}

pub fn view(model: Model) -> glui.Node(Msg) {
  let assert Ok(zh) = i18n.parse("zh-Hans")
  let assert Ok(ar) = i18n.parse("ar")
  let preferred = case model.language {
    Chinese -> [zh]
    English -> [i18n.en()]
    Arabic -> [ar]
    System ->
      case i18n.language(model.system) {
        "zh" -> [model.system, zh]
        _ -> [model.system]
      }
  }
  let t = messages.translator(preferred)
  let rtl = i18n.active_direction(t) == i18n.RightToLeft
  let example_title = messages.review_title_placeholder(t)
  let title = messages.review_title_label(t)
  let pin = messages.access_pin_label(t)
  let pin_help = messages.access_pin_help(t)
  let language = messages.language(t)
  let show_title = case string.trim(model.title) {
    "" -> example_title
    draft -> draft
  }
  let count = messages.invite_guests(t, count: model.count)
  let contrast = case model.contrast {
    Some(contrast) -> contrast
    None -> model.system_contrast
  }
  let content =
    layout.column([
      layout.column([
        typography.heading(1, messages.heading(t)),
        muted(messages.intro(t)),
      ])
        |> glui.style([s.gap(3), s.stretch(), s.start()])
        |> glui.style([s.gap(2)]),
      layout.column([
        typography.heading(3, language),
        button.button_group([
          language_button(
            messages.language_chinese(t),
            zh,
            Chinese,
            model.language,
            rtl,
          ),
          language_button(
            messages.language_english(t),
            i18n.en(),
            English,
            model.language,
            rtl,
          ),
          language_button(
            messages.language_arabic(t),
            ar,
            Arabic,
            model.language,
            rtl,
          ),
          language_button(
            messages.language_system(t, tag: i18n.tag(model.system)),
            i18n.active_locale(t),
            System,
            model.language,
            rtl,
          ),
        ])
          |> glui.label(language)
          |> glui.style([s.wrap(), s.gap(2)])
          |> glui.attr("role", "radiogroup"),
        layout.row([
          checkbox.checkbox(
            "locale-contrast",
            messages.contrast(t),
            contrast,
            False,
            SetContrast,
          ),
          button.ghost(messages.use_system_contrast(t), FollowContrast)
            |> glui.id("locale-contrast-system")
            |> glui.role("button")
            |> glui.label(messages.use_system_contrast(t))
            |> glui.tab_index(0)
            |> glui.disabled(model.contrast == None),
        ])
          |> glui.style([s.gap(3), s.items_center(), s.start()])
          |> glui.style([s.wrap(), s.gap(2)]),
      ])
        |> glui.style([s.gap(3), s.stretch(), s.start()])
        |> glui.style([s.gap(2)]),
      card.card([
        typography.heading(2, messages.preview(t)),
        layout.box([
          typography.heading(3, show_title),
          typography.text(count)
            |> glui.attr("role", "status")
            |> glui.style([s.text_px(18)]),
        ])
          |> glui.style([
            s.gap(3),
            s.stretch(),
            s.start(),
            s.p(4),
            s.rounded_px(10),
            s.bg_token("subtle"),
            s.border_px_token(1, "border_subtle"),
          ]),
        button.button_group([
          button.button(messages.add(t), ChangeCount(1))
            |> glui.id("locale-add")
            |> glui.role("button")
            |> glui.label(messages.add(t))
            |> glui.tab_index(0)
            |> glui.disabled(model.count == 99_999),
          button.secondary(messages.remove(t), ChangeCount(-1))
            |> glui.id("locale-remove")
            |> glui.role("button")
            |> glui.label(messages.remove(t))
            |> glui.tab_index(0)
            |> glui.disabled(model.count == 0),
          button.ghost(messages.sample_count(t), SampleCount)
            |> glui.id("locale-sample")
            |> glui.role("button")
            |> glui.label(messages.sample_count(t))
            |> glui.tab_index(0),
        ])
          |> glui.label(messages.guests(t))
          |> glui.style([s.wrap(), s.gap(2)]),
      ])
        |> glui.style([s.p(5), s.gap(3)])
        |> glui.style([s.gap(3)]),
      layout.column([
        label.label(title),
        input.input_with(
          input.Config(
            ..input.config("locale-title", title, model.title, EditTitle),
            placeholder: example_title,
            on_submit: Some(ConfirmTitle),
          ),
          input.styles(),
        )
          |> glui.attr("description", messages.review_title_help(t)),
        label.label(pin),
        input.input_with(
          input.Config(
            ..input.config("locale-pin", pin, model.pin, EditPin),
            mode: input.Password,
            on_submit: Some(ClearPin),
          ),
          input.styles(),
        )
          |> glui.attr("description", pin_help),
        muted(pin_help),
      ])
        |> glui.style([s.gap(3), s.stretch(), s.start()])
        |> glui.style([s.gap(2)]),
    ])
    |> glui.style([s.gap(3), s.stretch(), s.start()])
    |> glui.attr("role", "main")
    |> glui.style([
      s.w_percent(100),
      s.h_percent(100),
      s.scroll(),
      s.px(8),
      s.py(6),
      s.gap(5),
      s.bg_token("surface"),
      s.text_token("text"),
      s.at_max_width(600, [s.px(4), s.py(4), s.gap(4)]),
    ])
    |> lui_theme.light()
    |> i18n.apply(t)
  theme.high_contrast(content, contrast)
}

fn language_id(language: Language) -> String {
  case language {
    Chinese -> "locale-zh"
    English -> "locale-en"
    Arabic -> "locale-ar"
    System -> "locale-system"
  }
}

fn adjacent(language: Language, forward: Bool) -> Language {
  case language, forward {
    Chinese, True | Arabic, False -> English
    English, True | System, False -> Arabic
    Arabic, True | Chinese, False -> System
    System, True | English, False -> Chinese
  }
}

fn language_button(
  label: String,
  locale: i18n.Locale,
  language: Language,
  current: Language,
  rtl: Bool,
) -> glui.Node(Msg) {
  let emphasis = case language == current {
    True -> button.button
    False -> button.secondary
  }
  emphasis(label, LanguageChanged(language))
  |> glui.id(language_id(language))
  |> glui.role("button")
  |> glui.label(label)
  |> glui.tab_index(0)
  |> glui.attr("role", "radio")
  |> glui.attr("tab_index", case language == current {
    True -> "0"
    False -> "-1"
  })
  |> glui.checked(language == current)
  |> glui.listen("key_down", False, fn(key) {
    case key {
      "ArrowRight" -> #(LanguageChanged(adjacent(language, !rtl)), True)
      "ArrowLeft" -> #(LanguageChanged(adjacent(language, rtl)), True)
      "ArrowDown" -> #(LanguageChanged(adjacent(language, True)), True)
      "ArrowUp" -> #(LanguageChanged(adjacent(language, False)), True)
      "Home" -> #(LanguageChanged(Chinese), True)
      "End" -> #(LanguageChanged(System), True)
      _ -> #(LanguageChanged(current), False)
    }
  })
  // The language name has its own reading direction without moving the control.
  |> i18n.with_locale(locale)
}

fn muted(text: String) -> glui.Node(msg) {
  typography.text(text) |> glui.style([s.text_token("muted")])
}
