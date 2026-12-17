import gleam/int
import gleam/list
import gleam/option.{type Option, None, Some}
import glui_site/docs_data
import glui_site/i18n.{type Locale, En, Zh}
import glui_site/markdown.{type DocAst}
import glui_site/route.{
  type Route, DocsArticleRoute, HomeRoute, NotFoundRoute,
}
import glui_site/search.{type SearchDoc, type SearchHit}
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
    route: Route,
    current_doc: Option(#(String, DocAst)),
    active_heading: String,
    search_index: List(SearchDoc),
    search_open: Bool,
    search_query: String,
    search_results: List(SearchHit),
    search_selected: Int,
    mobile_menu_open: Bool,
    mobile_docs_open: Bool,
    mobile_toc_open: Bool,
    // Homepage interactive demo state
    hero_count: Int,
    hero_eval_count: Int,
    active_scenario: Scenario,
    branch_open: Bool,
    branch_eval_count: Int,
    keyed_reversed: Bool,
    keyed_moves: Int,
    install_tab: InstallTab,
    copied_id: Option(String),
  )
}

pub type Msg {
  UrlChanged(pathname: String, hash: String, should_push: Bool)
  NavigateTo(path: String, hash: String)
  SetLocale(Locale)
  ActiveHeadingChanged(String)
  OpenSearch
  CloseSearch
  SearchQueryChanged(String)
  SearchMove(Int)
  SearchConfirm
  HeroIncrement
  HeroDecrement
  HeroReset
  SelectScenario(Scenario)
  TriggerScenario
  SelectInstallTab(InstallTab)
  CopyCommand(id: String, text: String)
  CopyPermalink(slug: String)
  CopyCompleted(id: String, ok: Bool)
  ClearCopied(id: String)
  ToggleMobileMenu
  CloseMobileMenu
  ToggleMobileDocs
  ToggleMobileToc
}

pub fn init(_flags: Nil) -> #(Model, Effect(Msg)) {
  let #(pathname, hash) = read_initial_url()
  let #(locale, current_route) = route.parse_path(pathname)
  let index = search.build_index()
  let initial_doc = load_doc_for_route(current_route, None)
  let initial_heading = first_toc_id(initial_doc)
  let initial_results = search.query(index, "", locale)

  let m =
    Model(
      locale: locale,
      route: current_route,
      current_doc: initial_doc,
      active_heading: initial_heading,
      search_index: index,
      search_open: False,
      search_query: "",
      search_results: initial_results,
      search_selected: 0,
      mobile_menu_open: False,
      mobile_docs_open: False,
      mobile_toc_open: False,
      hero_count: 1,
      hero_eval_count: 0,
      active_scenario: CounterScenario,
      branch_open: False,
      branch_eval_count: 0,
      keyed_reversed: False,
      keyed_moves: 0,
      install_tab: LinuxSdk,
      copied_id: None,
    )

  let #(title, desc) = route.page_head(locale, current_route)
  let #(lang, code) = locale_attrs(locale)

  let setup =
    effect.from(fn(dispatch) {
      let _ = sync_head(lang, code, title, desc)
      let _ =
        install_spa_listeners(
          fn(p, h, push) { dispatch(UrlChanged(p, h, push)) },
          fn() { dispatch(OpenSearch) },
          fn() { dispatch(CloseSearch) },
          fn(id) { dispatch(ActiveHeadingChanged(id)) },
        )
      let _ = case current_route {
        HomeRoute -> refresh_reveals()
        DocsArticleRoute(_) -> refresh_docs_spy()
        _ -> Nil
      }
      case hash != "" {
        True -> scroll_after_navigation(hash)
        False -> Nil
      }
    })

  #(m, setup)
}

pub fn update(model: Model, msg: Msg) -> #(Model, Effect(Msg)) {
  case msg {
    UrlChanged(pathname, hash, should_push) ->
      apply_navigation(model, pathname, hash, should_push)

    NavigateTo(path, hash) -> apply_navigation(model, path, hash, True)

    SetLocale(next) -> {
      let target_route = case model.route {
        NotFoundRoute(_) -> HomeRoute
        other -> other
      }
      let next_path = route.to_path(next, target_route)
      let #(title, desc) = route.page_head(next, target_route)
      let #(lang, code) = locale_attrs(next)
      let next_results = search.query(model.search_index, model.search_query, next)
      let next_model =
        Model(
          ..model,
          locale: next,
          route: target_route,
          search_results: next_results,
          mobile_menu_open: False,
        )
      let eff =
        effect.from(fn(_dispatch) {
          let _ = replace_url(next_path, "")
          sync_head(lang, code, title, desc)
        })
      #(next_model, eff)
    }

    ActiveHeadingChanged(heading_id) ->
      case heading_id == model.active_heading {
        True -> #(model, effect.none())
        False -> #(Model(..model, active_heading: heading_id), effect.none())
      }

    OpenSearch -> {
      let results = search.query(model.search_index, model.search_query, model.locale)
      #(
        Model(
          ..model,
          search_open: True,
          search_results: results,
          search_selected: 0,
          mobile_menu_open: False,
        ),
        effect.from(fn(_dispatch) { focus_element("glui-search-input") }),
      )
    }

    CloseSearch -> #(Model(..model, search_open: False), effect.none())

    SearchQueryChanged(q) -> {
      let results = search.query(model.search_index, q, model.locale)
      #(
        Model(
          ..model,
          search_query: q,
          search_results: results,
          search_selected: 0,
        ),
        effect.none(),
      )
    }

    SearchMove(delta) -> {
      let total = list.length(model.search_results)
      case total <= 0 {
        True -> #(model, effect.none())
        False -> {
          let next_idx = int.clamp(model.search_selected + delta, 0, total - 1)
          #(Model(..model, search_selected: next_idx), effect.none())
        }
      }
    }

    SearchConfirm ->
      case list_at(model.search_results, model.search_selected) {
        Some(hit) -> {
          let target_path =
            route.to_path(model.locale, DocsArticleRoute(hit.guide.slug))
          let hash = case hit.heading_id {
            "" -> ""
            id -> "#" <> id
          }
          apply_navigation(
            Model(..model, search_open: False),
            target_path,
            hash,
            True,
          )
        }
        None -> #(Model(..model, search_open: False), effect.none())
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
      model,
      effect.from(fn(dispatch) {
        copy_text(text, fn(ok) { dispatch(CopyCompleted(id, ok)) })
      }),
    )

    CopyPermalink(slug) -> {
      let doc_slug = case model.route {
        DocsArticleRoute(s) -> s
        _ -> ""
      }
      let anchor_id = "anchor-" <> doc_slug <> "-" <> slug
      #(
        Model(..model, active_heading: slug),
        effect.from(fn(dispatch) {
          copy_permalink(slug, fn(ok) { dispatch(CopyCompleted(anchor_id, ok)) })
        }),
      )
    }

    CopyCompleted(id, ok) ->
      case ok {
        False -> #(model, effect.none())
        True -> #(
          Model(..model, copied_id: Some(id)),
          effect.from(fn(dispatch) {
            schedule_timeout(1800, fn() { dispatch(ClearCopied(id)) })
          }),
        )
      }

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

    ToggleMobileDocs -> #(
      Model(..model, mobile_docs_open: !model.mobile_docs_open),
      effect.none(),
    )

    ToggleMobileToc -> #(
      Model(..model, mobile_toc_open: !model.mobile_toc_open),
      effect.none(),
    )
  }
}

fn apply_navigation(
  model: Model,
  pathname: String,
  hash: String,
  should_push: Bool,
) -> #(Model, Effect(Msg)) {
  let #(next_locale, next_route) = route.parse_path(pathname)
  let same_route = next_route == model.route && next_locale == model.locale
  let next_doc = load_doc_for_route(next_route, model.current_doc)
  let next_heading = case hash {
    "" ->
      case same_route {
        True -> model.active_heading
        False -> first_toc_id(next_doc)
      }
    h ->
      case h {
        "#" <> rest -> rest
        other -> other
      }
  }
  let next_results = case next_locale == model.locale {
    True -> model.search_results
    False -> search.query(model.search_index, model.search_query, next_locale)
  }
  let canonical = case next_route {
    NotFoundRoute(raw) -> raw
    _ -> route.to_path(next_locale, next_route)
  }
  let #(title, desc) = route.page_head(next_locale, next_route)
  let #(lang, code) = locale_attrs(next_locale)

  let next_model =
    Model(
      ..model,
      locale: next_locale,
      route: next_route,
      current_doc: next_doc,
      active_heading: next_heading,
      search_open: False,
      search_results: next_results,
      mobile_menu_open: False,
      mobile_docs_open: False,
      mobile_toc_open: False,
    )

  let eff =
    effect.from(fn(_dispatch) {
      let _ = case should_push {
        True -> push_url(canonical, hash)
        False -> Nil
      }
      let _ = sync_head(lang, code, title, desc)
      let _ = scroll_after_navigation(hash)
      case next_route {
        HomeRoute -> refresh_reveals()
        DocsArticleRoute(_) -> refresh_docs_spy()
        _ -> Nil
      }
    })

  #(next_model, eff)
}

fn load_doc_for_route(
  current_route: Route,
  cached: Option(#(String, DocAst)),
) -> Option(#(String, DocAst)) {
  case current_route {
    DocsArticleRoute(slug) ->
      case cached {
        Some(#(cached_slug, _)) if cached_slug == slug -> cached
        _ ->
          case docs_data.raw_markdown(slug) {
            Ok(raw) -> Some(#(slug, markdown.parse_ast(raw)))
            Error(_) -> None
          }
      }
    _ -> cached
  }
}

fn first_toc_id(doc: Option(#(String, DocAst))) -> String {
  case doc {
    Some(#(_, ast)) ->
      case ast.toc {
        [first, ..] -> first.id
        [] -> ""
      }
    None -> ""
  }
}

fn locale_attrs(locale: Locale) -> #(String, String) {
  case locale {
    En -> #("en", "en")
    Zh -> #("zh-CN", "zh")
  }
}

fn list_at(items: List(a), idx: Int) -> Option(a) {
  case items, idx {
    [], _ -> None
    [head, ..], 0 -> Some(head)
    [_, ..tail], n if n > 0 -> list_at(tail, n - 1)
    _, _ -> None
  }
}

// ---------------------------------------------------------------------------
// JavaScript FFI bindings (with Erlang stubs for `gleam check --target erlang`)
// ---------------------------------------------------------------------------

@target(javascript)
@external(javascript, "../glui_site_ffi.mjs", "read_initial_url")
fn read_initial_url() -> #(String, String)

@target(erlang)
fn read_initial_url() -> #(String, String) {
  #("/", "")
}

@target(javascript)
@external(javascript, "../glui_site_ffi.mjs", "push_url")
fn push_url(path: String, hash: String) -> Nil

@target(erlang)
fn push_url(_path: String, _hash: String) -> Nil {
  Nil
}

@target(javascript)
@external(javascript, "../glui_site_ffi.mjs", "replace_url")
fn replace_url(path: String, hash: String) -> Nil

@target(erlang)
fn replace_url(_path: String, _hash: String) -> Nil {
  Nil
}

@target(javascript)
@external(javascript, "../glui_site_ffi.mjs", "sync_head")
fn sync_head(lang: String, locale: String, title: String, desc: String) -> Nil

@target(erlang)
fn sync_head(_lang: String, _locale: String, _title: String, _desc: String) -> Nil {
  Nil
}

@target(javascript)
@external(javascript, "../glui_site_ffi.mjs", "install_spa_listeners")
fn install_spa_listeners(
  on_navigate: fn(String, String, Bool) -> Nil,
  on_open_search: fn() -> Nil,
  on_close_search: fn() -> Nil,
  on_active_heading: fn(String) -> Nil,
) -> Nil

@target(erlang)
fn install_spa_listeners(
  _on_navigate: fn(String, String, Bool) -> Nil,
  _on_open_search: fn() -> Nil,
  _on_close_search: fn() -> Nil,
  _on_active_heading: fn(String) -> Nil,
) -> Nil {
  Nil
}

@target(javascript)
@external(javascript, "../glui_site_ffi.mjs", "refresh_docs_spy")
fn refresh_docs_spy() -> Nil

@target(erlang)
fn refresh_docs_spy() -> Nil {
  Nil
}

@target(javascript)
@external(javascript, "../glui_site_ffi.mjs", "scroll_after_navigation")
fn scroll_after_navigation(hash: String) -> Nil

@target(erlang)
fn scroll_after_navigation(_hash: String) -> Nil {
  Nil
}

@target(javascript)
@external(javascript, "../glui_site_ffi.mjs", "refresh_reveals")
fn refresh_reveals() -> Nil

@target(erlang)
fn refresh_reveals() -> Nil {
  Nil
}

@target(javascript)
@external(javascript, "../glui_site_ffi.mjs", "focus_element")
fn focus_element(id: String) -> Nil

@target(erlang)
fn focus_element(_id: String) -> Nil {
  Nil
}

@target(javascript)
@external(javascript, "../glui_site_ffi.mjs", "copy_text")
fn copy_text(text: String, on_done: fn(Bool) -> Nil) -> Nil

@target(erlang)
fn copy_text(_text: String, _on_done: fn(Bool) -> Nil) -> Nil {
  Nil
}

@target(javascript)
@external(javascript, "../glui_site_ffi.mjs", "copy_permalink")
fn copy_permalink(slug: String, on_done: fn(Bool) -> Nil) -> Nil

@target(erlang)
fn copy_permalink(_slug: String, _on_done: fn(Bool) -> Nil) -> Nil {
  Nil
}

@target(javascript)
@external(javascript, "../glui_site_ffi.mjs", "schedule_timeout")
fn schedule_timeout(ms: Int, callback: fn() -> Nil) -> Nil

@target(erlang)
fn schedule_timeout(_ms: Int, _callback: fn() -> Nil) -> Nil {
  Nil
}
