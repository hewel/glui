import effect
import gleam/int
import gleam/option.{type Option, None, Some}
import gleam/string
import lusx
import lusx/style as s
import lusx/theme
import subscription
import ui
import ui/components as c
import ui/i18n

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
  #(Model(Chinese, i18n.locale("en"), False, None, 2, "", ""), effect.none())
}

pub fn subscriptions(_: Model) -> subscription.Subscription(Msg) {
  subscription.batch([
    i18n.system_locale(SystemLocale),
    i18n.system_contrast(SystemContrast),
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

pub fn view(model: Model) -> ui.Node(Msg) {
  let locale = active_locale(model)
  let copy = copy_for(locale)
  let rtl = i18n.direction(locale) == i18n.RightToLeft
  let show_title = case string.trim(model.title) {
    "" -> copy.example_title
    title -> title
  }
  let count = count_text(locale, model.count)
  let contrast = case model.contrast {
    Some(contrast) -> contrast
    None -> model.system_contrast
  }
  let content =
    c.column([
      c.column([c.heading(copy.heading, 1), muted(copy.intro)])
        |> lusx.inline([s.gap(2)]),
      c.column([
        c.heading(copy.language, 3),
        c.button_group(copy.language, [
          language_button("简体中文", "zh-CN", Chinese, model.language, rtl),
          language_button("English", "en", English, model.language, rtl),
          language_button("العربية", "ar", Arabic, model.language, rtl),
          language_button(
            copy.system <> " (" <> i18n.tag(model.system) <> ")",
            i18n.tag(locale),
            System,
            model.language,
            rtl,
          ),
        ])
          |> ui.attr("role", "radiogroup"),
        c.row([
          c.checkbox(
            "locale-contrast",
            copy.contrast,
            contrast,
            False,
            SetContrast,
          ),
          c.button(
            "locale-contrast-system",
            copy.use_system_contrast,
            c.Quiet,
            model.contrast == None,
            FollowContrast,
          ),
        ])
          |> lusx.inline([s.wrap(), s.gap(2)]),
      ])
        |> lusx.inline([s.gap(2)]),
      c.card([
        c.heading(copy.preview, 2),
        c.panel([
          c.heading(show_title, 3),
          c.text(count)
            |> ui.attr("role", "status")
            |> lusx.inline([s.text_px(18)]),
        ]),
        c.button_group(copy.guests, [
          c.button(
            "locale-add",
            copy.add,
            c.Primary,
            model.count == 99_999,
            ChangeCount(1),
          ),
          c.button(
            "locale-remove",
            copy.remove,
            c.Secondary,
            model.count == 0,
            ChangeCount(-1),
          ),
          c.button(
            "locale-sample",
            copy.sample_count,
            c.Quiet,
            False,
            SampleCount,
          ),
        ]),
      ])
        |> lusx.inline([s.gap(3)]),
      c.column([
        c.label(copy.title),
        c.input(
          "locale-title",
          copy.title,
          model.title,
          placeholder: copy.example_title,
          disabled: False,
          invalid: False,
          change: EditTitle,
          submit: ConfirmTitle,
        )
          |> ui.attr("description", copy.title_help),
        c.label(copy.pin),
        c.password_input(
          "locale-pin",
          copy.pin,
          model.pin,
          placeholder: "",
          disabled: False,
          invalid: False,
          change: EditPin,
          submit: ClearPin,
        )
          |> ui.attr("description", copy.pin_help),
        muted(copy.pin_help),
      ])
        |> lusx.inline([s.gap(2)]),
    ])
    |> ui.attr("role", "main")
    |> lusx.inline([
      s.w_percent(100),
      s.h_percent(100),
      s.scroll(),
      s.px(8),
      s.py(6),
      s.gap(5),
      s.bg_token("surface"),
      s.text_token("text"),
      theme.light(),
      theme.token("accent", 0x235c50),
      theme.token("surface", 0xf3f5f0),
      theme.token("selection", 0xe1ede5),
      theme.token("border", 0xd3ded6),
      theme.token("muted", 0x50665d),
      s.at_max_width(600, [s.px(4), s.py(4), s.gap(4)]),
    ])
    |> i18n.apply(locale)
  i18n.high_contrast(content, contrast)
}

fn active_locale(model: Model) -> i18n.Locale {
  case model.language {
    Chinese -> i18n.locale("zh-CN")
    English -> i18n.locale("en")
    Arabic -> i18n.locale("ar")
    System ->
      case i18n.language(model.system) {
        "zh" | "en" | "ar" -> model.system
        _ -> i18n.locale("en")
      }
  }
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
  locale: String,
  language: Language,
  current: Language,
  rtl: Bool,
) -> ui.Node(Msg) {
  let emphasis = case language == current {
    True -> c.Primary
    False -> c.Secondary
  }
  c.button(
    language_id(language),
    label,
    emphasis,
    False,
    LanguageChanged(language),
  )
  |> ui.attr("role", "radio")
  |> ui.attr("tab_index", case language == current {
    True -> "0"
    False -> "-1"
  })
  |> ui.checked(language == current)
  |> ui.listen("key_down", False, fn(key) {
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
  |> i18n.apply(i18n.locale(locale))
}

fn muted(text: String) -> ui.Node(msg) {
  c.text(text) |> lusx.inline([s.text_token("muted")])
}

fn count_text(locale: i18n.Locale, count: Int) -> String {
  case i18n.language(locale) {
    "zh" -> i18n.plural_text(locale, count, [], "{count} 位参与者")
    "ar" ->
      i18n.plural_text(
        locale,
        count,
        [
          #(i18n.Zero, "لا يوجد مشاركون"),
          #(i18n.One, "مشارك واحد"),
          #(i18n.Two, "مشاركان"),
          #(i18n.Few, "{count} مشاركين"),
          #(i18n.Many, "{count} مشاركًا"),
        ],
        "{count} مشارك",
      )
    _ ->
      i18n.plural_text(
        locale,
        count,
        [#(i18n.One, "{count} guest")],
        "{count} guests",
      )
  }
}

type Copy {
  Copy(
    heading: String,
    intro: String,
    language: String,
    system: String,
    contrast: String,
    use_system_contrast: String,
    preview: String,
    example_title: String,
    guests: String,
    add: String,
    remove: String,
    sample_count: String,
    title: String,
    title_help: String,
    pin: String,
    pin_help: String,
  )
}

fn copy_for(locale: i18n.Locale) -> Copy {
  case i18n.language(locale) {
    "zh" ->
      Copy(
        "语言与可访问性",
        "切换语言或对比度，查看评审邀请的排版与人数。",
        "界面语言",
        "跟随系统",
        "高对比度",
        "使用系统对比度",
        "邀请预览",
        "产品设计评审",
        "参与人数",
        "增加一人",
        "减少一人",
        "大数字示例",
        "评审名称",
        "评审名称会显示在邀请预览中。",
        "访问口令",
        "口令不会显示在预览中或向屏幕阅读器公开。按 Enter 清除。",
      )
    "ar" ->
      Copy(
        "اللغة وإمكانية الوصول",
        "بدّل اللغة أو التباين لمراجعة تخطيط الدعوة وعدد المشاركين.",
        "لغة الواجهة",
        "لغة النظام",
        "تباين عالٍ",
        "تباين النظام",
        "معاينة الدعوة",
        "مراجعة تصميم المنتج",
        "عدد المشاركين",
        "إضافة مشارك",
        "إزالة مشارك",
        "مثال لعدد كبير",
        "اسم المراجعة",
        "يظهر اسم المراجعة في معاينة الدعوة.",
        "رمز الدخول",
        "لا يظهر الرمز في المعاينة ولا يُعرض لقارئ الشاشة. اضغط Enter لمسحه.",
      )
    _ ->
      Copy(
        "Language and accessibility",
        "Switch language or contrast to review the invitation layout and guest count.",
        "Interface language",
        "Use system",
        "High contrast",
        "Use system contrast",
        "Invitation preview",
        "Product design review",
        "Guests",
        "Add one",
        "Remove one",
        "Try a large number",
        "Review name",
        "The review name appears in the invitation preview.",
        "Access code",
        "The code is not shown in the preview or exposed to screen readers. Press Enter to clear it.",
      )
  }
}
