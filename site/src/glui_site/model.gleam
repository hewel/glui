import gleam/option.{type Option, None, Some}
import glui_site/i18n.{type Locale, En, Zh}
import lustre/effect.{type Effect}

pub type Scenario {
  CounterScenario
  BranchScenario
  KeyedScenario
}

pub type InstallTab {
  LinuxSdk
  FromSource
}

pub type Model {
  Model(
    locale: Locale,
    hero_count: Int,
    hero_eval_count: Int,
    active_scenario: Scenario,
    branch_open: Bool,
    branch_eval_count: Int,
    keyed_reversed: Bool,
    keyed_moves: Int,
    install_tab: InstallTab,
    copied_id: Option(String),
    mobile_menu_open: Bool,
  )
}

pub type Msg {
  SetLocale(Locale)
  HeroIncrement
  HeroDecrement
  HeroReset
  SelectScenario(Scenario)
  TriggerScenario
  SelectInstallTab(InstallTab)
  CopyCommand(id: String, text: String)
  ClearCopied(id: String)
  ToggleMobileMenu
  CloseMobileMenu
}

pub fn initial(locale: Locale) -> Model {
  Model(
    locale: locale,
    hero_count: 1,
    hero_eval_count: 0,
    active_scenario: CounterScenario,
    branch_open: False,
    branch_eval_count: 0,
    keyed_reversed: False,
    keyed_moves: 0,
    install_tab: LinuxSdk,
    copied_id: None,
    mobile_menu_open: False,
  )
}

pub fn init(_flags: Nil) -> #(Model, Effect(Msg)) {
  let locale = case read_initial_locale() {
    "zh" -> Zh
    _ -> En
  }
  #(initial(locale), effect.none())
}

pub fn update(model: Model, msg: Msg) -> #(Model, Effect(Msg)) {
  case msg {
    SetLocale(next) -> {
      let code = case next {
        En -> "en"
        Zh -> "zh"
      }
      #(
        Model(..model, locale: next, mobile_menu_open: False),
        effect.from(fn(_dispatch) { set_document_locale(code) }),
      )
    }

    HeroIncrement -> #(
      Model(
        ..model,
        hero_count: model.hero_count + 1,
        hero_eval_count: model.hero_eval_count + 1,
      ),
      effect.none(),
    )

    HeroDecrement -> #(
      Model(
        ..model,
        hero_count: model.hero_count - 1,
        hero_eval_count: model.hero_eval_count + 1,
      ),
      effect.none(),
    )

    HeroReset -> #(
      Model(
        ..model,
        hero_count: 0,
        hero_eval_count: model.hero_eval_count + 1,
      ),
      effect.none(),
    )

    SelectScenario(scenario) -> #(
      Model(..model, active_scenario: scenario),
      effect.none(),
    )

    TriggerScenario ->
      case model.active_scenario {
        CounterScenario -> #(
          Model(
            ..model,
            hero_count: model.hero_count + 1,
            hero_eval_count: model.hero_eval_count + 1,
          ),
          effect.none(),
        )
        BranchScenario -> #(
          Model(
            ..model,
            branch_open: !model.branch_open,
            branch_eval_count: model.branch_eval_count + 1,
          ),
          effect.none(),
        )
        KeyedScenario -> #(
          Model(
            ..model,
            keyed_reversed: !model.keyed_reversed,
            keyed_moves: model.keyed_moves + 1,
          ),
          effect.none(),
        )
      }

    SelectInstallTab(tab) -> #(Model(..model, install_tab: tab), effect.none())

    CopyCommand(id, text) -> #(
      Model(..model, copied_id: Some(id)),
      effect.from(fn(dispatch) {
        let _ = copy_text(text)
        schedule_timeout(1800, fn() { dispatch(ClearCopied(id)) })
      }),
    )

    ClearCopied(id) ->
      case model.copied_id {
        Some(current) if current == id -> #(
          Model(..model, copied_id: None),
          effect.none(),
        )
        _ -> #(model, effect.none())
      }

    ToggleMobileMenu -> #(
      Model(..model, mobile_menu_open: !model.mobile_menu_open),
      effect.none(),
    )

    CloseMobileMenu -> #(Model(..model, mobile_menu_open: False), effect.none())
  }
}

@target(javascript)
@external(javascript, "../glui_site_ffi.mjs", "read_initial_locale")
fn read_initial_locale() -> String

@target(erlang)
fn read_initial_locale() -> String {
  "en"
}

@target(javascript)
@external(javascript, "../glui_site_ffi.mjs", "set_document_locale")
fn set_document_locale(code: String) -> Nil

@target(erlang)
fn set_document_locale(_code: String) -> Nil {
  Nil
}

@target(javascript)
@external(javascript, "../glui_site_ffi.mjs", "copy_text")
fn copy_text(text: String) -> Nil

@target(erlang)
fn copy_text(_text: String) -> Nil {
  Nil
}

@target(javascript)
@external(javascript, "../glui_site_ffi.mjs", "schedule_timeout")
fn schedule_timeout(ms: Int, callback: fn() -> Nil) -> Nil

@target(erlang)
fn schedule_timeout(_ms: Int, _callback: fn() -> Nil) -> Nil {
  Nil
}
