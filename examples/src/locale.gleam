import gleam/int
import gleam/option.{type Option, None, Some}
import gleam/string
import glui
import glui/components as c
import glui/effect
import glui/i18n
import glui/style as s
import glui/subscription
import glui/theme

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
    translator: i18n.Translator,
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
  let assert Ok(bundle) = i18n.bundle(english(), [chinese(), arabic()])
  let t = i18n.translator(bundle, [zh()])
  #(Model(Chinese, i18n.en(), t, False, None, 2, "", ""), effect.none())
}

pub fn subscriptions(_: Model) -> subscription.Subscription(Msg) {
  subscription.batch([
    i18n.system_locale(SystemLocale),
    theme.system_contrast(SystemContrast),
  ])
}

pub fn update(model: Model, message: Msg) -> #(Model, effect.Effect(Msg)) {
  let next = case message {
    LanguageChanged(language) -> select_language(model, language, model.system)
    SystemLocale(system) -> select_language(model, model.language, system)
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
  let t = model.translator
  let rtl = i18n.active_direction(t) == i18n.RightToLeft
  let label = fn(key) { i18n.text(t, key, []) }
  let example_title = label("example-title")
  let title = label("title")
  let pin = label("pin")
  let pin_help = label("pin-help")
  let language = label("language")
  let show_title = case string.trim(model.title) {
    "" -> example_title
    draft -> draft
  }
  let count = i18n.text(t, "count", [#("count", i18n.Integer(model.count))])
  let contrast = case model.contrast {
    Some(contrast) -> contrast
    None -> model.system_contrast
  }
  let content =
    c.column([
      c.column([c.heading(label("heading"), 1), muted(label("intro"))])
        |> glui.style([s.gap(2)]),
      c.column([
        c.heading(language, 3),
        c.button_group(language, [
          language_button("简体中文", zh(), Chinese, model.language, rtl),
          language_button("English", i18n.en(), English, model.language, rtl),
          language_button("العربية", ar(), Arabic, model.language, rtl),
          language_button(
            label("system") <> " (" <> i18n.tag(model.system) <> ")",
            i18n.active_locale(t),
            System,
            model.language,
            rtl,
          ),
        ])
          |> glui.attr("role", "radiogroup"),
        c.row([
          c.checkbox(
            "locale-contrast",
            label("contrast"),
            contrast,
            False,
            SetContrast,
          ),
          c.button(
            "locale-contrast-system",
            label("use-system-contrast"),
            c.Quiet,
            model.contrast == None,
            FollowContrast,
          ),
        ])
          |> glui.style([s.wrap(), s.gap(2)]),
      ])
        |> glui.style([s.gap(2)]),
      c.card([
        c.heading(label("preview"), 2),
        c.panel([
          c.heading(show_title, 3),
          c.text(count)
            |> glui.attr("role", "status")
            |> glui.style([s.text_px(18)]),
        ]),
        c.button_group(label("guests"), [
          c.button(
            "locale-add",
            label("add"),
            c.Primary,
            model.count == 99_999,
            ChangeCount(1),
          ),
          c.button(
            "locale-remove",
            label("remove"),
            c.Secondary,
            model.count == 0,
            ChangeCount(-1),
          ),
          c.button(
            "locale-sample",
            label("sample-count"),
            c.Quiet,
            False,
            SampleCount,
          ),
        ]),
      ])
        |> glui.style([s.gap(3)]),
      c.column([
        c.label(title),
        c.input(
          "locale-title",
          title,
          model.title,
          placeholder: example_title,
          disabled: False,
          invalid: False,
          change: EditTitle,
          submit: ConfirmTitle,
        )
          |> glui.attr("description", label("title-help")),
        c.label(pin),
        c.password_input(
          "locale-pin",
          pin,
          model.pin,
          placeholder: "",
          disabled: False,
          invalid: False,
          change: EditPin,
          submit: ClearPin,
        )
          |> glui.attr("description", pin_help),
        muted(pin_help),
      ])
        |> glui.style([s.gap(2)]),
    ])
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
      theme.light(),
      s.at_max_width(600, [s.px(4), s.py(4), s.gap(4)]),
    ])
    |> i18n.apply(t)
  theme.high_contrast(content, contrast)
}

fn zh() -> i18n.Locale {
  let assert Ok(locale) = i18n.parse("zh")
  locale
}

fn ar() -> i18n.Locale {
  let assert Ok(locale) = i18n.parse("ar")
  locale
}

fn select_language(
  model: Model,
  language: Language,
  system: i18n.Locale,
) -> Model {
  let preferred = case language {
    Chinese -> zh()
    English -> i18n.en()
    Arabic -> ar()
    System -> system
  }
  Model(
    ..model,
    language: language,
    system: system,
    translator: i18n.reselect(model.translator, [preferred]),
  )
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
  c.text(text) |> glui.style([s.text_token("muted")])
}

fn chinese() -> i18n.Catalog {
  let assert Ok(catalog) =
    i18n.catalog(zh(), [
      #("heading", i18n.Pattern("语言与可访问性")),
      #("intro", i18n.Pattern("切换语言或对比度，查看评审邀请的排版与人数。")),
      #("language", i18n.Pattern("界面语言")),
      #("system", i18n.Pattern("跟随系统")),
      #("contrast", i18n.Pattern("高对比度")),
      #("use-system-contrast", i18n.Pattern("使用系统对比度")),
      #("preview", i18n.Pattern("邀请预览")),
      #("example-title", i18n.Pattern("产品设计评审")),
      #("guests", i18n.Pattern("参与人数")),
      #("add", i18n.Pattern("增加一人")),
      #("remove", i18n.Pattern("减少一人")),
      #("sample-count", i18n.Pattern("大数字示例")),
      #("title", i18n.Pattern("评审名称")),
      #("title-help", i18n.Pattern("评审名称会显示在邀请预览中。")),
      #("pin", i18n.Pattern("访问口令")),
      #("pin-help", i18n.Pattern("口令不会显示在预览中或向屏幕阅读器公开。按 Enter 清除。")),
      #("count", i18n.Cardinal("count", [], [], i18n.Pattern("{count} 位参与者"))),
    ])
  catalog
}

fn arabic() -> i18n.Catalog {
  let assert Ok(catalog) =
    i18n.catalog(ar(), [
      #("heading", i18n.Pattern("اللغة وإمكانية الوصول")),
      #(
        "intro",
        i18n.Pattern(
          "بدّل اللغة أو التباين لمراجعة تخطيط الدعوة وعدد المشاركين.",
        ),
      ),
      #("language", i18n.Pattern("لغة الواجهة")),
      #("system", i18n.Pattern("لغة النظام")),
      #("contrast", i18n.Pattern("تباين عالٍ")),
      #("use-system-contrast", i18n.Pattern("تباين النظام")),
      #("preview", i18n.Pattern("معاينة الدعوة")),
      #("example-title", i18n.Pattern("مراجعة تصميم المنتج")),
      #("guests", i18n.Pattern("عدد المشاركين")),
      #("add", i18n.Pattern("إضافة مشارك")),
      #("remove", i18n.Pattern("إزالة مشارك")),
      #("sample-count", i18n.Pattern("مثال لعدد كبير")),
      #("title", i18n.Pattern("اسم المراجعة")),
      #("title-help", i18n.Pattern("يظهر اسم المراجعة في معاينة الدعوة.")),
      #("pin", i18n.Pattern("رمز الدخول")),
      #(
        "pin-help",
        i18n.Pattern(
          "لا يظهر الرمز في المعاينة ولا يُعرض لقارئ الشاشة. اضغط Enter لمسحه.",
        ),
      ),
      #(
        "count",
        i18n.Cardinal(
          "count",
          [],
          [
            #(i18n.Zero, i18n.Pattern("لا يوجد مشاركون")),
            #(i18n.One, i18n.Pattern("مشارك واحد")),
            #(i18n.Two, i18n.Pattern("مشاركان")),
            #(i18n.Few, i18n.Pattern("{count} مشاركين")),
            #(i18n.Many, i18n.Pattern("{count} مشاركًا")),
          ],
          i18n.Pattern("{count} مشارك"),
        ),
      ),
    ])
  catalog
}

fn english() -> i18n.Catalog {
  let assert Ok(catalog) =
    i18n.catalog(i18n.en(), [
      #("heading", i18n.Pattern("Language and accessibility")),
      #(
        "intro",
        i18n.Pattern(
          "Switch language or contrast to review the invitation layout and guest count.",
        ),
      ),
      #("language", i18n.Pattern("Interface language")),
      #("system", i18n.Pattern("Use system")),
      #("contrast", i18n.Pattern("High contrast")),
      #("use-system-contrast", i18n.Pattern("Use system contrast")),
      #("preview", i18n.Pattern("Invitation preview")),
      #("example-title", i18n.Pattern("Product design review")),
      #("guests", i18n.Pattern("Guests")),
      #("add", i18n.Pattern("Add one")),
      #("remove", i18n.Pattern("Remove one")),
      #("sample-count", i18n.Pattern("Try a large number")),
      #("title", i18n.Pattern("Review name")),
      #(
        "title-help",
        i18n.Pattern("The review name appears in the invitation preview."),
      ),
      #("pin", i18n.Pattern("Access code")),
      #(
        "pin-help",
        i18n.Pattern(
          "The code is not shown in the preview or exposed to screen readers. Press Enter to clear it.",
        ),
      ),
      #(
        "count",
        i18n.Cardinal(
          "count",
          [],
          [#(i18n.One, i18n.Pattern("{count} guest"))],
          i18n.Pattern("{count} guests"),
        ),
      ),
    ])
  catalog
}
