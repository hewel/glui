import gleam/int
import gleam/list
import gleam/option.{Some}
import glui_site/docs_view
import glui_site/i18n.{type Copy, En, Zh}
import glui_site/icons
import glui_site/model.{
  type Model, type Msg, BranchScenario, CloseMobileMenu, CopyCommand,
  CounterScenario, FromSource, HeroDecrement, HeroIncrement, HeroReset,
  KeyedScenario, LinuxSdk, OpenSearch, SelectInstallTab, SelectScenario,
  SetLocale, ToggleMobileMenu, TriggerScenario,
}
import glui_site/route.{
  DocsArticleRoute, DocsIndexRoute, HomeRoute, NotFoundRoute,
}
import lustre/attribute.{alt, attribute, class, href, id, rel, src, target}
import lustre/element.{type Element}
import lustre/element/html
import lustre/event

const repo_url = "https://github.com/hewel/glui"

const install_sdk_cmd = "curl -fsSL https://github.com/hewel/glui/releases/download/v0.3.0-rc.1/install.sh | sh -s -- --version v0.3.0-rc.1"

const install_sdk_block = "curl -fsSL \\\n  https://github.com/hewel/glui/releases/download/v0.3.0-rc.1/install.sh \\\n  | sh -s -- --version v0.3.0-rc.1"

const install_source_cmd = "git clone https://github.com/hewel/glui.git\ncd glui\n./glui run --entry showcase"

pub fn page(model: Model) -> Element(Msg) {
  let c = i18n.get(model.locale)
  let docs_base = route.docs_prefix(model.locale)

  let main_content = case model.route {
    HomeRoute ->
      html.main([class("flex-1")], [
        hero_section(model, c, docs_base),
        capabilities_section(c, docs_base),
        pipeline_section(model, c, docs_base),
        sdk_section(c, docs_base),
        install_section(model, c, docs_base),
      ])
    DocsIndexRoute ->
      html.main([class("flex-1 flex flex-col")], [docs_view.index_view(model)])
    DocsArticleRoute(slug) ->
      case route.find_guide(slug), model.current_doc {
        Some(guide), Some(#(loaded_slug, ast)) if loaded_slug == slug ->
          html.main([class("flex-1 flex flex-col")], [
            docs_view.article_view(model, guide, ast, copy_swap_icon),
          ])
        _, _ ->
          html.main([class("flex-1")], [
            docs_view.not_found_view(model, docs_base <> "/" <> slug <> "/"),
          ])
      }
    NotFoundRoute(missing) ->
      html.main([class("flex-1")], [docs_view.not_found_view(model, missing)])
  }

  html.div([class("prism-backdrop min-h-screen flex flex-col text-[#1D1922]")], [
    top_header(model, c, docs_base),
    main_content,
    footer_section(model, c, docs_base),
    docs_view.search_modal(model),
  ])
}

// ---------------------------------------------------------------------------
// 1. Sticky Translucent Fluent Acrylic Header (Unified SPA Shell)
// ---------------------------------------------------------------------------

fn top_header(model: Model, c: Copy, docs_base: String) -> Element(Msg) {
  let home_url = route.home_path(model.locale)
  let is_docs = case model.route {
    DocsIndexRoute | DocsArticleRoute(_) -> True
    _ -> False
  }
  let container_max = case is_docs {
    True -> "max-w-[1360px]"
    False -> "max-w-[1200px]"
  }
  let search_label = case model.locale {
    En -> "Search"
    Zh -> "搜索"
  }

  html.header([class("sticky top-0 z-30 fluent-topbar")], [
    html.div(
      [
        class(
          "mx-auto "
          <> container_max
          <> " px-4 sm:px-6 lg:px-8 h-16 flex items-center justify-between gap-4",
        ),
      ],
      [
        // Official Glui S01 Logo + Brand wordmark + version pill
        html.a(
          [
            href(home_url),
            class("glui-brand inline-flex items-center gap-2.5 shrink-0"),
          ],
          [
            icons.glui_logo("nav", "w-8 h-8 text-[#1D1922] shrink-0"),
            html.span(
              [
                class(
                  "text-[18px] font-bold tracking-[-0.025em] text-[#1D1922]",
                ),
              ],
              [html.text("Glui")],
            ),
            html.span(
              [
                class(
                  "font-mono text-[11px] font-medium px-2 py-0.5 rounded-md bg-[#FDF1FB] text-[#8C2D7D] border border-[#B847A6]/15",
                ),
              ],
              [html.text("v0.3.0")],
            ),
          ],
        ),
        // Desktop navigation
        html.nav(
          [
            attribute("aria-label", "Primary"),
            class("hidden md:flex items-center gap-1"),
          ],
          [
            nav_link(docs_base <> "/", c.nav_docs, is_docs),
            nav_link(home_url <> "#reactivity", c.nav_reactivity, False),
            nav_link(home_url <> "#sdk", c.nav_sdk, False),
            nav_link(home_url <> "#install", c.nav_install, False),
          ],
        ),
        // Right controls: Search trigger + EN / 中文 segmented switch + GitHub + Mobile menu
        html.div([class("flex items-center gap-2")], [
          html.button(
            [
              attribute("type", "button"),
              attribute("aria-label", search_label),
              event.on_click(OpenSearch),
              class(
                "inline-flex items-center gap-2 h-9 px-2.5 sm:px-3 rounded-lg text-[13px] font-medium text-[#524C5A] bg-white/80 border border-[#1D1922]/[0.1] hover:bg-white hover:border-[#B847A6]/35 hover:text-[#1D1922] transition-colors cursor-pointer",
              ),
            ],
            [
              icons.search("w-3.5 h-3.5 shrink-0"),
              html.span([class("hidden sm:inline")], [html.text(search_label)]),
              html.kbd(
                [
                  class(
                    "hidden lg:inline-block font-mono text-[10.5px] px-1.5 py-0.5 rounded bg-[#F4F2F6] text-[#524C5A]",
                  ),
                ],
                [html.text("⌘K")],
              ),
            ],
          ),
          locale_switcher(model),
          html.a(
            [
              href(repo_url),
              target("_blank"),
              rel("noopener noreferrer"),
              class(
                "hidden sm:inline-flex items-center gap-1.5 h-9 px-3 rounded-lg text-[13.5px] font-medium text-[#1D1922] bg-white/80 border border-[#1D1922]/[0.1] hover:bg-white hover:border-[#1D1922]/[0.2] transition-colors",
              ),
            ],
            [
              icons.github("w-4 h-4"),
              html.span([], [html.text(c.nav_github)]),
            ],
          ),
          html.button(
            [
              attribute("type", "button"),
              attribute("aria-label", "Toggle menu"),
              attribute(
                "aria-expanded",
                case model.mobile_menu_open {
                  True -> "true"
                  False -> "false"
                },
              ),
              event.on_click(ToggleMobileMenu),
              class(
                "md:hidden inline-flex items-center justify-center w-10 h-10 rounded-lg text-[#1D1922] bg-white/85 border border-[#1D1922]/[0.1]",
              ),
            ],
            [
              case model.mobile_menu_open {
                True -> icons.close("w-5 h-5")
                False -> icons.menu("w-5 h-5")
              },
            ],
          ),
        ]),
      ],
    ),
    // Mobile drawer
    case model.mobile_menu_open {
      True ->
        html.div(
          [
            class(
              "md:hidden border-t border-[#1D1922]/[0.08] bg-white/95 backdrop-blur-xl px-4 py-3 space-y-1",
            ),
          ],
          [
            mobile_nav_link(docs_base <> "/", c.nav_docs),
            mobile_nav_link(home_url <> "#reactivity", c.nav_reactivity),
            mobile_nav_link(home_url <> "#sdk", c.nav_sdk),
            mobile_nav_link(home_url <> "#install", c.nav_install),
            html.a(
              [
                href(repo_url),
                target("_blank"),
                rel("noopener noreferrer"),
                event.on_click(CloseMobileMenu),
                class(
                  "flex items-center gap-2 px-3 py-2.5 rounded-lg text-[15px] font-medium text-[#1D1922] hover:bg-[#1D1922]/[0.04]",
                ),
              ],
              [icons.github("w-4 h-4"), html.text(c.nav_github)],
            ),
          ],
        )
      False -> html.div([class("hidden")], [])
    },
  ])
}

fn nav_link(url: String, label: String, active: Bool) -> Element(Msg) {
  let cls = case active {
    True ->
      "px-3 py-1.5 rounded-lg text-[14px] font-semibold text-[#8C2D7D] bg-[#FDF1FB] transition-colors"
    False ->
      "px-3 py-1.5 rounded-lg text-[14px] font-medium text-[#524C5A] hover:text-[#1D1922] hover:bg-[#1D1922]/[0.045] transition-colors"
  }
  html.a([href(url), class(cls)], [html.text(label)])
}

fn mobile_nav_link(url: String, label: String) -> Element(Msg) {
  html.a(
    [
      href(url),
      event.on_click(CloseMobileMenu),
      class(
        "block px-3 py-2.5 rounded-lg text-[15px] font-medium text-[#1D1922] hover:bg-[#1D1922]/[0.045]",
      ),
    ],
    [html.text(label)],
  )
}

fn locale_switcher(model: Model) -> Element(Msg) {
  let en_active = model.locale == En
  html.div(
    [
      attribute("role", "group"),
      attribute("aria-label", "Language"),
      class(
        "inline-flex items-center rounded-lg bg-[#1D1922]/[0.05] p-0.5 text-[12.5px] font-medium",
      ),
    ],
    [
      html.button(
        [
          attribute("type", "button"),
          attribute(
            "aria-pressed",
            case en_active {
              True -> "true"
              False -> "false"
            },
          ),
          event.on_click(SetLocale(En)),
          class(case en_active {
            True ->
              "px-2.5 py-1 rounded-[6px] bg-white text-[#1D1922] shadow-[0_1px_2px_rgba(29,25,34,0.08)] cursor-pointer transition-colors"
            False ->
              "px-2.5 py-1 rounded-[6px] text-[#524C5A] hover:text-[#1D1922] cursor-pointer transition-colors"
          }),
        ],
        [html.text("EN")],
      ),
      html.button(
        [
          attribute("type", "button"),
          attribute(
            "aria-pressed",
            case !en_active {
              True -> "true"
              False -> "false"
            },
          ),
          event.on_click(SetLocale(Zh)),
          class(case !en_active {
            True ->
              "px-2.5 py-1 rounded-[6px] bg-white text-[#1D1922] shadow-[0_1px_2px_rgba(29,25,34,0.08)] cursor-pointer transition-colors"
            False ->
              "px-2.5 py-1 rounded-[6px] text-[#524C5A] hover:text-[#1D1922] cursor-pointer transition-colors"
          }),
        ],
        [html.text("中文")],
      ),
    ],
  )
}

// ---------------------------------------------------------------------------
// 2. Hero Section (Open Editorial Pitch + Single Unified Live MVU Window)
// ---------------------------------------------------------------------------

fn hero_section(model: Model, c: Copy, docs_base: String) -> Element(Msg) {
  let cli_copied = model.copied_id == Some("hero-cli")

  html.section([class("pt-12 pb-16 sm:pt-16 sm:pb-20 lg:pt-20 lg:pb-24")], [
    html.div([class("mx-auto max-w-[1200px] px-4 sm:px-6 lg:px-8")], [
      html.div(
        [
          class(
            "grid grid-cols-1 lg:grid-cols-12 gap-10 lg:gap-11 items-center",
          ),
        ],
        [
          // Left editorial pitch column (leads directly with crisp H1, no meaningless version pill)
          html.div([class("lg:col-span-6")], [
            html.h1(
              [
                class(
                  "hero-stagger-1 text-[2.6rem] sm:text-[3.35rem] lg:text-[3.75rem] font-bold tracking-[-0.034em] leading-[1.06] text-[#1D1922]",
                ),
              ],
              [
                html.span([class("block")], [html.text(c.hero_line_1)]),
                html.span([class("block gleam-gradient-text")], [
                  html.text(c.hero_line_2),
                ]),
              ],
            ),
            html.p(
              [
                class(
                  "hero-stagger-2 mt-5 text-[16.5px] leading-[1.68] text-[#524C5A] max-w-[54ch]",
                ),
              ],
              [html.text(c.hero_body)],
            ),
            // Primary / Secondary CTAs
            html.div(
              [class("hero-stagger-3 mt-7 flex flex-wrap items-center gap-3")],
              [
                html.a(
                  [
                    href(docs_base <> "/getting-started/"),
                    class("group fluent-btn fluent-btn-primary px-5"),
                  ],
                  [
                    icons.sparkles("w-4 h-4"),
                    html.span([], [html.text(c.hero_cta_primary)]),
                    icons.arrow_right(
                      "w-4 h-4 transition-transform group-hover:translate-x-0.5",
                    ),
                  ],
                ),
                html.a(
                  [
                    href(repo_url),
                    target("_blank"),
                    rel("noopener noreferrer"),
                    class("fluent-btn fluent-btn-secondary px-4"),
                  ],
                  [
                    icons.github("w-4 h-4"),
                    html.span([], [html.text(c.hero_cta_secondary)]),
                  ],
                ),
              ],
            ),
            // Flat inline CLI copy bar (single lightweight pill)
            html.div(
              [
                class(
                  "hero-stagger-4 mt-6 rounded-[11px] bg-white/85 backdrop-blur-sm border border-[#1D1922]/[0.09] p-1.5 pl-3.5 flex items-center justify-between gap-2 max-w-[590px]",
                ),
              ],
              [
                html.div(
                  [
                    class(
                      "flex items-center gap-2 min-w-0 flex-1 overflow-x-auto pr-4 cli-scroll-fade",
                    ),
                  ],
                  [
                    html.span(
                      [
                        class(
                          "font-mono text-[12px] text-[#B847A6] font-semibold select-none shrink-0",
                        ),
                      ],
                      [html.text("$")],
                    ),
                    html.code(
                      [
                        class(
                          "font-mono text-[12px] text-[#1D1922] whitespace-nowrap",
                        ),
                      ],
                      [html.text(install_sdk_cmd)],
                    ),
                  ],
                ),
                html.button(
                  [
                    attribute("type", "button"),
                    event.on_click(CopyCommand("hero-cli", install_sdk_cmd)),
                    class(
                      "shrink-0 inline-flex items-center gap-1.5 h-8 px-2.5 rounded-lg text-[12px] font-medium bg-[#F4F2F6] text-[#1D1922] hover:bg-[#FDF1FB] hover:text-[#8C2D7D] transition-colors cursor-pointer",
                    ),
                  ],
                  [
                    copy_swap_icon(cli_copied),
                    html.span([], [
                      html.text(case cli_copied {
                        True -> c.hero_cli_copied
                        False -> c.hero_cli_copy
                      }),
                    ]),
                  ],
                ),
              ],
            ),
          ]),
          // Right: ONE unified split showcase window (zero nested card walls)
          html.div([class("lg:col-span-6 hero-stagger-5")], [
            hero_showcase(model, c),
          ]),
        ],
      ),
    ]),
  ])
}

fn hero_showcase(model: Model, c: Copy) -> Element(Msg) {
  let count_str = int.to_string(model.hero_count)
  let evals_str = int.to_string(model.hero_eval_count)
  let pulse_cls = case model.hero_eval_count {
    0 -> ""
    n ->
      case n % 2 == 0 {
        True -> "slot-pulse-a"
        False -> "slot-pulse-b"
      }
  }
  let pop_cls = case model.hero_eval_count {
    0 -> ""
    n ->
      case n % 2 == 0 {
        True -> "num-pop-a"
        False -> "num-pop-b"
      }
  }

  html.div([class("fluent-window")], [
    // Top half: Seamless warm obsidian-charcoal Gleam source pane
    html.div([class("bg-[#1B1720] text-[#F2EEF6]")], [
      html.div(
        [
          class(
            "px-4 py-2.5 bg-[#25202C] border-b border-white/[0.07] flex items-center justify-between gap-2",
          ),
        ],
        [
          html.div([class("flex items-center gap-2")], [
            icons.code("w-3.5 h-3.5 text-[#FFAFF3]"),
            html.span(
              [class("font-mono text-[12px] font-medium text-[#F2EEF6]")],
              [html.text(c.showcase_tab)],
            ),
          ]),
          html.span(
            [
              class(
                "inline-flex items-center gap-1.5 font-mono text-[11px] px-2 py-0.5 rounded-md bg-[#1E756B]/28 text-[#87E5C5]",
              ),
            ],
            [
              html.span([class("live-dot w-1.5 h-1.5 rounded-full bg-[#87E5C5]")], []),
              html.text(c.showcase_status),
            ],
          ),
        ],
      ),
      html.pre(
        [
          class(
            "m-0 px-5 py-4 overflow-x-auto font-mono text-[12.5px] leading-[1.68] text-[#F2EEF6]",
          ),
        ],
        [
          html.code([], [
            syn("syn-kw", "pub fn "),
            syn("syn-fn", "view"),
            html.text("(model: "),
            syn("syn-ty", "Model"),
            html.text(") -> "),
            syn("syn-ty", "Node"),
            html.text("("),
            syn("syn-ty", "Msg"),
            html.text(") {\n"),
            html.text("  glui."),
            syn("syn-fn", "column"),
            html.text("([], [\n"),
            html.text("    glui."),
            syn("syn-fn", "text"),
            html.text("("),
            syn("syn-str", "\"Count: \""),
            html.text(" <> int."),
            syn("syn-fn", "to_string"),
            html.text("(model."),
            syn("syn-num", "count"),
            html.text(")),\n"),
            html.text("    glui."),
            syn("syn-fn", "row"),
            html.text("([], [\n"),
            html.text("      shadcn."),
            syn("syn-fn", "button"),
            html.text("("),
            syn("syn-str", "\"-1\""),
            html.text(", "),
            syn("syn-ty", "Dec"),
            html.text("),\n"),
            html.text("      shadcn."),
            syn("syn-fn", "button"),
            html.text("("),
            syn("syn-str", "\"+1\""),
            html.text(", "),
            syn("syn-ty", "Inc"),
            html.text("),\n"),
            html.text("    ]),\n"),
            html.text("  ])\n"),
            html.text("}"),
          ]),
        ],
      ),
    ]),
    // Bottom half: Seamless light native interactive preview (zero inner nested cards)
    html.div([class("px-5 py-4 bg-white")], [
      html.div(
        [class("flex flex-wrap items-center justify-between gap-2 mb-3.5")],
        [
          html.div([class("flex items-center gap-2 shrink-0")], [
            icons.app_window("w-4 h-4 text-[#B847A6] shrink-0"),
            html.span(
              [
                class(
                  "font-mono text-[12px] font-semibold text-[#1D1922] whitespace-nowrap",
                ),
              ],
              [html.text(c.showcase_preview_title)],
            ),
          ]),
          html.span([class("text-[12px] text-[#716A7A]")], [
            html.text(c.showcase_hint),
          ]),
        ],
      ),
      html.div(
        [class("flex flex-wrap items-center justify-between gap-4")],
        [
          html.div([class("flex items-baseline gap-2.5")], [
            html.span([class("text-[13.5px] font-medium text-[#716A7A]")], [
              html.text(c.showcase_count_label),
            ]),
            html.span(
              [
                class(
                  "font-mono num-tabular text-[30px] font-bold tracking-[-0.03em] text-[#1D1922] "
                  <> pop_cls,
                ),
              ],
              [html.text(count_str)],
            ),
          ]),
          html.div([class("flex items-center gap-2")], [
            html.button(
              [
                attribute("type", "button"),
                event.on_click(HeroDecrement),
                class("fluent-btn fluent-btn-secondary px-3.5 font-mono"),
              ],
              [html.text(c.showcase_dec)],
            ),
            html.button(
              [
                attribute("type", "button"),
                event.on_click(HeroIncrement),
                class("fluent-btn fluent-btn-primary px-4 font-mono"),
              ],
              [html.text(c.showcase_inc)],
            ),
            html.button(
              [
                attribute("type", "button"),
                event.on_click(HeroReset),
                class(
                  "fluent-btn px-3 text-[13px] font-medium text-[#524C5A] hover:text-[#1D1922] hover:bg-[#F4F2F6]",
                ),
              ],
              [html.text(c.showcase_reset)],
            ),
          ]),
        ],
      ),
    ]),
    // Hairline-separated flat telemetry footer strip
    html.div(
      [
        class(
          "px-5 py-2.5 bg-[#FCFBFD] border-t border-[#1D1922]/[0.07] flex flex-wrap items-center justify-between gap-2 text-[12px]",
        ),
      ],
      [
        html.div(
          [
            class(
              "inline-flex items-center gap-2 px-2.5 py-1 rounded-md bg-[#EBF6F5] text-[#175C54] font-mono "
              <> pulse_cls,
            ),
          ],
          [
            html.span([class("font-medium")], [
              html.text(c.showcase_slot_derived),
            ]),
            html.span([class("opacity-45")], [html.text("·")]),
            html.span([class("num-tabular font-semibold")], [
              html.text(evals_str <> " " <> c.showcase_updates_label),
            ]),
          ],
        ),
        html.div([class("inline-flex items-center gap-2 font-mono text-[#716A7A]")], [
          html.span([], [html.text(c.showcase_slot_static)]),
          html.span([class("opacity-45")], [html.text("·")]),
          html.span([class("num-tabular")], [html.text(c.showcase_static_zero)]),
        ]),
      ],
    ),
  ])
}

// ---------------------------------------------------------------------------
// 3. Four Core Capabilities (Single-Level Fluent Cards + Curated Prism Tones)
// ---------------------------------------------------------------------------

fn capabilities_section(c: Copy, docs_base: String) -> Element(Msg) {
  html.section(
    [
      id("overview"),
      attribute("data-reveal", ""),
      class("scroll-mt-20 py-14 sm:py-18 border-t border-[#1D1922]/[0.07]"),
    ],
    [
      html.div([class("mx-auto max-w-[1200px] px-4 sm:px-6 lg:px-8")], [
        html.div([class("max-w-[60ch] mb-9")], [
          html.h2(
            [
              class(
                "text-[1.75rem] sm:text-[2.15rem] font-bold tracking-[-0.025em] text-[#1D1922] leading-[1.16]",
              ),
            ],
            [html.text(c.cap_heading)],
          ),
          html.p(
            [class("mt-3 text-[15.5px] leading-[1.65] text-[#524C5A]")],
            [html.text(c.cap_sub)],
          ),
        ]),
        html.div([class("grid grid-cols-1 md:grid-cols-2 gap-4 sm:gap-5")], [
          capability_card(
            "zap",
            "bg-[#FDF1FB] border-[#B847A6]/15",
            "duo-icon duo-icon-zap",
            "text-[#8C2D7D]",
            c.cap_1_title,
            c.cap_1_tag,
            c.cap_1_desc,
            c.cap_1_link,
            docs_base <> "/reactivity/",
            ["SubTemplate", "Derived", "Branch", "Keyed"],
          ),
          capability_card(
            "app-windows",
            "bg-[#F4F2F6] border-[#4A4552]/14",
            "duo-icon duo-icon-lift",
            "text-[#4A4552]",
            c.cap_2_title,
            c.cap_2_tag,
            c.cap_2_desc,
            c.cap_2_link,
            docs_base <> "/components/",
            ["AccessKit", "Tokens", "Light / Dark / HC"],
          ),
          capability_card(
            "shield",
            "bg-[#EBF6F5] border-[#1E756B]/15",
            "duo-icon duo-icon-pop",
            "text-[#175C54]",
            c.cap_3_title,
            c.cap_3_tag,
            c.cap_3_desc,
            c.cap_3_link,
            docs_base <> "/effects-and-security/",
            ["cap-std", "SQLite", "HostRegistry", "HostedSurface"],
          ),
          capability_card(
            "globe",
            "bg-[#EBF6F5] border-[#1E756B]/15",
            "duo-icon duo-icon-spin",
            "text-[#175C54]",
            c.cap_4_title,
            c.cap_4_tag,
            c.cap_4_desc,
            c.cap_4_link,
            docs_base <> "/i18n/",
            [".ftl + CLDR", "RTL", "F12 Replay", ".smoke"],
          ),
        ]),
      ]),
    ],
  )
}

fn capability_card(
  icon_name: String,
  well_tone: String,
  icon_motion: String,
  link_tone: String,
  title: String,
  tag: String,
  desc: String,
  link_label: String,
  link_href: String,
  chips: List(String),
) -> Element(Msg) {
  html.a(
    [
      href(link_href),
      class("fluent-card group p-6 flex flex-col justify-between gap-5"),
    ],
    [
      html.div([], [
        html.div([class("flex items-center justify-between gap-3 mb-4")], [
          html.div(
            [
              class(
                "duo-well w-11 h-11 rounded-[12px] border flex items-center justify-center shrink-0 "
                <> well_tone,
              ),
            ],
            [
              html.img([
                src("/icons/duotone/" <> icon_name <> ".svg"),
                alt(""),
                class("w-6 h-6 " <> icon_motion),
              ]),
            ],
          ),
          html.span(
            [
              class(
                "font-mono text-[11.5px] font-medium text-[#716A7A]",
              ),
            ],
            [html.text(tag)],
          ),
        ]),
        html.h3(
          [
            class(
              "text-[18.5px] font-semibold tracking-[-0.015em] text-[#1D1922] group-hover:text-[#8C2D7D] transition-colors",
            ),
          ],
          [html.text(title)],
        ),
        html.p([class("mt-2.5 text-[14.5px] leading-[1.65] text-[#524C5A]")], [
          html.text(desc),
        ]),
        html.div(
          [class("mt-4 flex flex-wrap items-center gap-x-3 gap-y-1")],
          list.map(chips, fn(chip) {
            html.span(
              [class("font-mono text-[11.5px] text-[#716A7A]")],
              [html.text("· " <> chip)],
            )
          }),
        ),
      ]),
      html.div(
        [
          class(
            "pt-4 border-t border-[#1D1922]/[0.06] flex items-center justify-between text-[13.5px] font-semibold "
            <> link_tone,
          ),
        ],
        [
          html.span([], [html.text(link_label)]),
          icons.arrow_right(
            "w-4 h-4 transition-transform group-hover:translate-x-1",
          ),
        ],
      ),
    ],
  )
}

// ---------------------------------------------------------------------------
// 4. Pipeline (Flat Open Stepper) & Unified Workbench (Zero Nested Cards)
// ---------------------------------------------------------------------------

fn pipeline_section(model: Model, c: Copy, docs_base: String) -> Element(Msg) {
  html.section(
    [
      id("reactivity"),
      attribute("data-reveal", ""),
      class("scroll-mt-20 py-14 sm:py-18 border-t border-[#1D1922]/[0.07]"),
    ],
    [
      html.div([class("mx-auto max-w-[1200px] px-4 sm:px-6 lg:px-8")], [
        html.div(
          [
            class(
              "flex flex-col md:flex-row md:items-end justify-between gap-4 mb-8",
            ),
          ],
          [
            html.div([class("max-w-[60ch]")], [
              html.h2(
                [
                  class(
                    "text-[1.75rem] sm:text-[2.15rem] font-bold tracking-[-0.025em] text-[#1D1922] leading-[1.16]",
                  ),
                ],
                [html.text(c.pipe_heading)],
              ),
              html.p(
                [class("mt-3 text-[15.5px] leading-[1.65] text-[#524C5A]")],
                [html.text(c.pipe_sub)],
              ),
            ]),
            html.a(
              [
                href(docs_base <> "/architecture/"),
                class(
                  "group inline-flex items-center gap-1.5 text-[14px] font-semibold text-[#8C2D7D] hover:text-[#B847A6] shrink-0",
                ),
              ],
              [
                html.text(c.bench_docs_cta),
                icons.arrow_right(
                  "w-4 h-4 transition-transform group-hover:translate-x-0.5",
                ),
              ],
            ),
          ],
        ),
        // Flat open 4-stage pipeline stepper directly on canvas (no nested mini-cards)
        html.div(
          [
            class(
              "grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-4 py-5 mb-8 border-y border-[#1D1922]/[0.08]",
            ),
          ],
          [
            pipeline_stage(
              "01",
              "bg-[#FDF1FB] text-[#8C2D7D]",
              c.pipe_stage_1_title,
              c.pipe_stage_1_sub,
              True,
            ),
            pipeline_stage(
              "02",
              "bg-[#F4F2F6] text-[#4A4552]",
              c.pipe_stage_2_title,
              c.pipe_stage_2_sub,
              True,
            ),
            pipeline_stage(
              "03",
              "bg-[#F4F2F6] text-[#4A4552]",
              c.pipe_stage_3_title,
              c.pipe_stage_3_sub,
              True,
            ),
            pipeline_stage(
              "04",
              "bg-[#EBF6F5] text-[#175C54]",
              c.pipe_stage_4_title,
              c.pipe_stage_4_sub,
              False,
            ),
          ],
        ),
        // Unified single-level Workbench window
        workbench_panel(model, c),
      ]),
    ],
  )
}

fn pipeline_stage(
  step: String,
  badge_tone: String,
  title: String,
  sub: String,
  show_arrow: Bool,
) -> Element(Msg) {
  html.div([class("flex items-center justify-between gap-3")], [
    html.div([class("flex items-center gap-3 min-w-0")], [
      html.span(
        [
          class(
            "font-mono num-tabular text-[12px] font-semibold w-7 h-7 rounded-full flex items-center justify-center shrink-0 "
            <> badge_tone,
          ),
        ],
        [html.text(step)],
      ),
      html.div([class("min-w-0")], [
        html.div([class("font-mono text-[14px] font-semibold text-[#1D1922]")], [
          html.text(title),
        ]),
        html.div([class("text-[12.5px] text-[#716A7A] truncate")], [
          html.text(sub),
        ]),
      ]),
    ]),
    case show_arrow {
      True ->
        icons.arrow_right("hidden lg:block w-4 h-4 text-[#B3ABC0] shrink-0")
      False -> html.span([class("hidden")], [])
    },
  ])
}

fn workbench_panel(model: Model, c: Copy) -> Element(Msg) {
  let action_label = case model.active_scenario {
    CounterScenario -> c.bench_action_counter
    BranchScenario -> c.bench_action_branch
    KeyedScenario -> c.bench_action_keyed
  }
  let note_text = case model.active_scenario {
    CounterScenario -> c.bench_note_counter
    BranchScenario -> c.bench_note_branch
    KeyedScenario -> c.bench_note_keyed
  }

  html.div([class("fluent-window")], [
    // Unified top toolbar
    html.div(
      [
        class(
          "px-4 sm:px-5 py-3.5 bg-[#FCFBFD] border-b border-[#1D1922]/[0.08] flex flex-wrap items-center justify-between gap-3",
        ),
      ],
      [
        html.div(
          [
            attribute("role", "tablist"),
            class(
              "inline-flex flex-wrap items-center gap-1 rounded-[10px] bg-[#1D1922]/[0.05] p-1",
            ),
          ],
          [
            scenario_tab(
              model.active_scenario == CounterScenario,
              CounterScenario,
              c.bench_tab_counter,
            ),
            scenario_tab(
              model.active_scenario == BranchScenario,
              BranchScenario,
              c.bench_tab_branch,
            ),
            scenario_tab(
              model.active_scenario == KeyedScenario,
              KeyedScenario,
              c.bench_tab_keyed,
            ),
          ],
        ),
        html.button(
          [
            attribute("type", "button"),
            event.on_click(TriggerScenario),
            class("fluent-btn fluent-btn-primary px-4"),
          ],
          [icons.zap("w-4 h-4"), html.text(action_label)],
        ),
      ],
    ),
    // Seamless 2-column interior (left dark code bay | right flat hairline execution plan)
    html.div([class("grid grid-cols-1 lg:grid-cols-12 items-stretch")], [
      html.div([class("lg:col-span-6 bg-[#1B1720] text-[#F2EEF6] flex flex-col")], [
        html.div(
          [
            class(
              "px-5 py-2.5 bg-[#25202C] border-b border-white/[0.06] font-mono text-[12px] text-[#B7AFC2]",
            ),
          ],
          [html.text(c.bench_source_label)],
        ),
        html.pre(
          [
            class(
              "m-0 px-5 py-4 overflow-x-auto font-mono text-[12.5px] leading-[1.7] text-[#F2EEF6] flex-1",
            ),
          ],
          [html.code([], workbench_source_code(model))],
        ),
      ]),
      html.div(
        [
          class(
            "lg:col-span-6 bg-white lg:border-l border-t lg:border-t-0 border-[#1D1922]/[0.08] flex flex-col justify-between",
          ),
        ],
        [
          html.div([], [
            html.div(
              [
                class(
                  "px-5 py-2.5 bg-[#FCFBFD] border-b border-[#1D1922]/[0.06] font-mono text-[12px] font-semibold text-[#524C5A]",
                ),
              ],
              [html.text(c.bench_slots_label)],
            ),
            html.div(
              [class("divide-y divide-[#1D1922]/[0.06]")],
              workbench_plan_rows(model, c),
            ),
          ]),
          html.p(
            [
              class(
                "px-5 py-3.5 text-[13.5px] leading-[1.6] text-[#524C5A] bg-[#FCFBFD]/70 border-t border-[#1D1922]/[0.06]",
              ),
            ],
            [html.text(note_text)],
          ),
        ],
      ),
    ]),
  ])
}

fn scenario_tab(
  active: Bool,
  scenario: model.Scenario,
  label: String,
) -> Element(Msg) {
  html.button(
    [
      attribute("type", "button"),
      attribute("role", "tab"),
      attribute(
        "aria-selected",
        case active {
          True -> "true"
          False -> "false"
        },
      ),
      event.on_click(SelectScenario(scenario)),
      class(case active {
        True ->
          "px-3.5 py-2 rounded-[8px] text-[13px] font-semibold bg-white text-[#1D1922] shadow-[0_1px_2px_rgba(29,25,34,0.08)] cursor-pointer transition-colors"
        False ->
          "px-3.5 py-2 rounded-[8px] text-[13px] font-medium text-[#524C5A] hover:text-[#1D1922] cursor-pointer transition-colors"
      }),
    ],
    [html.text(label)],
  )
}

fn workbench_source_code(model: Model) -> List(Element(Msg)) {
  case model.active_scenario {
    CounterScenario -> [
      syn("syn-kw", "pub fn "),
      syn("syn-fn", "counter_card"),
      html.text("(model: "),
      syn("syn-ty", "Model"),
      html.text(") {\n"),
      html.text("  glui."),
      syn("syn-fn", "column"),
      html.text("([], [\n"),
      html.text("    glui."),
      syn("syn-fn", "text"),
      html.text("("),
      syn("syn-str", "\"Counter\""),
      html.text("),\n"),
      html.text("    glui."),
      syn("syn-fn", "text"),
      html.text("(int."),
      syn("syn-fn", "to_string"),
      html.text("(model."),
      syn("syn-num", "count"),
      html.text(")),\n"),
      html.text("    shadcn."),
      syn("syn-fn", "button"),
      html.text("("),
      syn("syn-str", "\"+1\""),
      html.text(", "),
      syn("syn-ty", "Increment"),
      html.text("),\n"),
      html.text("  ])\n"),
      html.text("}"),
    ]
    BranchScenario -> [
      syn("syn-kw", "case "),
      html.text("model."),
      syn("syn-num", "show_details"),
      html.text(" {\n"),
      html.text("  "),
      syn("syn-ty", "True"),
      html.text(" -> details_panel(model."),
      syn("syn-num", "metrics"),
      html.text(")\n"),
      html.text("  "),
      syn("syn-ty", "False"),
      html.text(" -> glui."),
      syn("syn-fn", "text"),
      html.text("("),
      syn("syn-str", "\"Collapsed\""),
      html.text(")\n"),
      html.text("}"),
    ]
    KeyedScenario -> [
      html.text("glui."),
      syn("syn-fn", "keyed_list_by"),
      html.text("(\n"),
      html.text("  model."),
      syn("syn-num", "items"),
      html.text(",\n"),
      html.text("  "),
      syn("syn-kw", "fn"),
      html.text("(item) { item."),
      syn("syn-num", "id"),
      html.text(" },\n"),
      html.text("  "),
      syn("syn-kw", "fn"),
      html.text("(item) { row_template(item) },\n"),
      html.text(")"),
    ]
  }
}

fn workbench_plan_rows(model: Model, c: Copy) -> List(Element(Msg)) {
  case model.active_scenario {
    CounterScenario -> [
      plan_row(
        "SubTemplate #0 · heading & layout",
        "reads: ∅",
        c.bench_skip_tag,
        False,
        0,
      ),
      plan_row(
        "Derived [slot 0] · text(count=" <> int.to_string(model.hero_count) <> ")",
        "reads: {model.count}",
        c.bench_eval_tag,
        True,
        model.hero_eval_count,
      ),
      plan_row(
        "SubTemplate #1 · button(\"+1\")",
        "reads: ∅",
        c.bench_skip_tag,
        False,
        0,
      ),
    ]
    BranchScenario -> {
      let open = model.branch_open
      [
        plan_row(
          "Branch discr · model.show_details == "
            <> case open {
              True -> "True"
              False -> "False"
            },
          "flips: " <> int.to_string(model.branch_eval_count),
          c.bench_eval_tag,
          True,
          model.branch_eval_count,
        ),
        plan_row(
          "Arm #0 · details_panel(metrics)",
          "guarded subtree",
          case open {
            True -> c.bench_eval_tag
            False -> c.bench_skip_tag
          },
          open,
          model.branch_eval_count,
        ),
        plan_row(
          "Arm #1 · text(\"Collapsed\")",
          "static fallback",
          case open {
            True -> c.bench_skip_tag
            False -> c.bench_reuse_tag
          },
          !open,
          0,
        ),
      ]
    }
    KeyedScenario -> {
      let #(first, second, third) = case model.keyed_reversed {
        False -> #("row#alpha", "row#beta", "row#gamma")
        True -> #("row#gamma", "row#alpha", "row#beta")
      }
      [
        plan_row(
          "Keyed [0] · " <> first,
          "moves: " <> int.to_string(model.keyed_moves),
          case model.keyed_moves > 0 {
            True -> c.bench_moved_tag
            False -> c.bench_reuse_tag
          },
          model.keyed_moves > 0,
          model.keyed_moves,
        ),
        plan_row(
          "Keyed [1] · " <> second,
          "stable key",
          c.bench_reuse_tag,
          False,
          0,
        ),
        plan_row(
          "Keyed [2] · " <> third,
          "stable key",
          c.bench_reuse_tag,
          False,
          0,
        ),
      ]
    }
  }
}

fn plan_row(
  label: String,
  meta: String,
  badge: String,
  active: Bool,
  pulse_tick: Int,
) -> Element(Msg) {
  let pulse_cls = case active && pulse_tick > 0 {
    False -> ""
    True ->
      case pulse_tick % 2 == 0 {
        True -> "slot-pulse-a"
        False -> "slot-pulse-b"
      }
  }
  let badge_cls = case active {
    True -> "bg-[#EBF6F5] text-[#175C54] " <> pulse_cls
    False -> "bg-[#F4F2F6] text-[#524C5A]"
  }
  let row_bg = case active {
    True -> "bg-[#EBF6F5]/35"
    False -> "bg-white"
  }

  html.div(
    [
      class(
        "px-5 py-3.5 flex flex-wrap items-center justify-between gap-2 transition-colors "
        <> row_bg,
      ),
    ],
    [
      html.div([class("min-w-0")], [
        html.div([class("font-mono text-[12.5px] font-semibold text-[#1D1922]")], [
          html.text(label),
        ]),
        html.div([class("font-mono text-[11.5px] text-[#716A7A]")], [
          html.text(meta),
        ]),
      ]),
      html.span(
        [
          class(
            "font-mono text-[11px] font-semibold px-2.5 py-0.5 rounded-md shrink-0 "
            <> badge_cls,
          ),
        ],
        [html.text(badge)],
      ),
    ],
  )
}

// ---------------------------------------------------------------------------
// 5. Three-Layer SDK (3 Cards) & Flat Open Examples Grid (Zero Card Nesting)
// ---------------------------------------------------------------------------

fn sdk_section(c: Copy, docs_base: String) -> Element(Msg) {
  html.section(
    [
      id("sdk"),
      attribute("data-reveal", ""),
      class("scroll-mt-20 py-14 sm:py-18 border-t border-[#1D1922]/[0.07]"),
    ],
    [
      html.div([class("mx-auto max-w-[1200px] px-4 sm:px-6 lg:px-8")], [
        html.div(
          [
            class(
              "flex flex-col md:flex-row md:items-end justify-between gap-4 mb-9",
            ),
          ],
          [
            html.div([class("max-w-[60ch]")], [
              html.h2(
                [
                  class(
                    "text-[1.75rem] sm:text-[2.15rem] font-bold tracking-[-0.025em] text-[#1D1922] leading-[1.16]",
                  ),
                ],
                [html.text(c.sdk_heading)],
              ),
              html.p(
                [class("mt-3 text-[15.5px] leading-[1.65] text-[#524C5A]")],
                [html.text(c.sdk_sub)],
              ),
            ]),
            html.a(
              [
                href(docs_base <> "/components/"),
                class(
                  "group inline-flex items-center gap-1.5 text-[14px] font-semibold text-[#8C2D7D] hover:text-[#B847A6] shrink-0",
                ),
              ],
              [
                html.text(c.sdk_docs_cta),
                icons.arrow_right(
                  "w-4 h-4 transition-transform group-hover:translate-x-0.5",
                ),
              ],
            ),
          ],
        ),
        html.div([class("grid grid-cols-1 md:grid-cols-3 gap-4 sm:gap-5")], [
          sdk_layer_card(
            "layers",
            "bg-[#F4F2F6] border-[#4A4552]/14",
            "duo-icon duo-icon-lift",
            c.sdk_layer_1_name,
            c.sdk_layer_1_meta,
            c.sdk_layer_1_desc,
          ),
          sdk_layer_card(
            "cpu",
            "bg-[#FDF1FB] border-[#B847A6]/15",
            "duo-icon duo-icon-pop",
            c.sdk_layer_2_name,
            c.sdk_layer_2_meta,
            c.sdk_layer_2_desc,
          ),
          sdk_layer_card(
            "package",
            "bg-[#EBF6F5] border-[#1E756B]/15",
            "duo-icon duo-icon-lift",
            c.sdk_layer_3_name,
            c.sdk_layer_3_meta,
            c.sdk_layer_3_desc,
          ),
        ]),
      ]),
    ],
  )
}

fn sdk_layer_card(
  icon_name: String,
  well_tone: String,
  icon_motion: String,
  name: String,
  meta: String,
  desc: String,
) -> Element(Msg) {
  html.div([class("fluent-card p-5 flex flex-col gap-3")], [
    html.div([class("flex items-center justify-between gap-2")], [
      html.div(
        [
          class(
            "duo-well w-10 h-10 rounded-[10px] border flex items-center justify-center shrink-0 "
            <> well_tone,
          ),
        ],
        [
          html.img([
            src("/icons/duotone/" <> icon_name <> ".svg"),
            alt(""),
            class("w-6 h-6 " <> icon_motion),
          ]),
        ],
      ),
      html.span([class("font-mono text-[11.5px] font-medium text-[#716A7A]")], [
        html.text(meta),
      ]),
    ]),
    html.h3([class("font-mono text-[15px] font-semibold text-[#1D1922]")], [
      html.text(name),
    ]),
    html.p([class("text-[14px] leading-[1.6] text-[#524C5A]")], [
      html.text(desc),
    ]),
  ])
}

// ---------------------------------------------------------------------------
// 6. Install (Open Canvas + Code Frame) & Trust Boundary (1 Card + Open Links)
// ---------------------------------------------------------------------------

fn install_section(model: Model, c: Copy, docs_base: String) -> Element(Msg) {
  let is_sdk = model.install_tab == LinuxSdk
  let cmd_copy = case is_sdk {
    True -> install_sdk_cmd
    False -> install_source_cmd
  }
  let cmd_display = case is_sdk {
    True -> install_sdk_block
    False -> install_source_cmd
  }
  let note = case is_sdk {
    True -> c.install_sdk_note
    False -> c.install_source_note
  }
  let copied = model.copied_id == Some("install-cmd")

  html.section(
    [
      id("install"),
      attribute("data-reveal", ""),
      class("scroll-mt-20 py-14 sm:py-18 border-t border-[#1D1922]/[0.07]"),
    ],
    [
      html.div([class("mx-auto max-w-[1200px] px-4 sm:px-6 lg:px-8")], [
        html.div([class("grid grid-cols-1 lg:grid-cols-12 gap-10 items-start")], [
          // Left: Open on canvas — heading + segmented switch + standalone dark code window
          html.div([class("lg:col-span-7")], [
            html.h2(
              [
                class(
                  "text-[1.7rem] sm:text-[2rem] font-bold tracking-[-0.025em] text-[#1D1922] leading-[1.16]",
                ),
              ],
              [html.text(c.install_heading)],
            ),
            html.p(
              [class("mt-3 text-[15px] leading-[1.65] text-[#524C5A] max-w-[58ch]")],
              [html.text(c.install_sub)],
            ),
            html.div(
              [
                attribute("role", "tablist"),
                class(
                  "mt-5 inline-flex flex-wrap items-center gap-1 rounded-[10px] bg-[#1D1922]/[0.05] p-1",
                ),
              ],
              [
                install_tab_btn(is_sdk, LinuxSdk, c.install_tab_sdk),
                install_tab_btn(!is_sdk, FromSource, c.install_tab_source),
              ],
            ),
            html.div([class("mt-4 fluent-code-frame")], [
              html.div(
                [
                  class(
                    "px-4 py-2.5 bg-[#25202C] border-b border-white/[0.07] flex items-center justify-between",
                  ),
                ],
                [
                  html.span([class("font-mono text-[11.5px] text-[#B7AFC2]")], [
                    html.text("sh"),
                  ]),
                  html.button(
                    [
                      attribute("type", "button"),
                      event.on_click(CopyCommand("install-cmd", cmd_copy)),
                      class(
                        "inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[12px] font-medium bg-white/[0.07] text-[#F2EEF6] hover:bg-white/[0.15] transition-colors cursor-pointer",
                      ),
                    ],
                    [
                      copy_swap_icon(copied),
                      html.span([], [
                        html.text(case copied {
                          True -> c.hero_cli_copied
                          False -> c.hero_cli_copy
                        }),
                      ]),
                    ],
                  ),
                ],
              ),
              html.pre(
                [
                  class(
                    "m-0 p-4 overflow-x-auto font-mono text-[12.5px] leading-[1.7] text-[#F2EEF6]",
                  ),
                ],
                [html.code([], [html.text(cmd_display)])],
              ),
            ]),
            html.p([class("mt-4 text-[13.5px] leading-[1.62] text-[#524C5A]")], [
              html.text(note),
            ]),
            html.a(
              [
                href(docs_base <> "/distribution/"),
                class(
                  "group mt-4 inline-flex items-center gap-1.5 text-[13.5px] font-semibold text-[#8C2D7D] hover:text-[#B847A6]",
                ),
              ],
              [
                html.text(c.install_docs_cta),
                icons.arrow_right(
                  "w-4 h-4 transition-transform group-hover:translate-x-0.5",
                ),
              ],
            ),
          ]),
          // Right: ONE crisp card for Trust Boundary + open lightweight docs directory
          html.div([class("lg:col-span-5 space-y-7")], [
            html.div([class("fluent-card p-5 sm:p-6")], [
              html.div([class("flex items-center gap-3 mb-3.5")], [
                html.div(
                  [
                    class(
                      "duo-well w-10 h-10 rounded-[10px] bg-[#EBF6F5] border border-[#1E756B]/15 flex items-center justify-center shrink-0",
                    ),
                  ],
                  [
                    html.img([
                      src("/icons/duotone/shield.svg"),
                      alt(""),
                      class("w-6 h-6 duo-icon duo-icon-pop"),
                    ]),
                  ],
                ),
                html.h3(
                  [class("text-[17px] font-semibold text-[#1D1922]")],
                  [html.text(c.security_title)],
                ),
              ]),
              html.p([class("text-[14.5px] leading-[1.65] text-[#524C5A]")], [
                html.text(c.security_body),
              ]),
              html.a(
                [
                  href(docs_base <> "/effects-and-security/"),
                  class(
                    "group mt-4 inline-flex items-center gap-1.5 text-[13.5px] font-semibold text-[#175C54] hover:text-[#1E756B]",
                  ),
                ],
                [
                  html.text(c.security_docs_cta),
                  icons.arrow_right(
                    "w-4 h-4 transition-transform group-hover:translate-x-0.5",
                  ),
                ],
              ),
            ]),
            // Open lightweight docs index directly on canvas
            html.div([class("px-1")], [
              html.div([class("flex items-center gap-2.5 mb-3")], [
                html.img([
                  src("/icons/duotone/book-open.svg"),
                  alt(""),
                  class("w-5 h-5"),
                ]),
                html.h3(
                  [class("text-[15px] font-semibold text-[#1D1922]")],
                  [html.text(c.footer_guides_heading)],
                ),
              ]),
              html.div(
                [class("grid grid-cols-1 sm:grid-cols-2 gap-x-4 gap-y-0.5")],
                list.map(c.footer_guides, fn(g) {
                  let #(label, slug) = g
                  html.a(
                    [
                      href(docs_base <> "/" <> slug <> "/"),
                      class(
                        "group flex items-center justify-between gap-2 py-2 border-b border-[#1D1922]/[0.06] text-[13.5px] font-medium text-[#524C5A] hover:text-[#8C2D7D] transition-colors",
                      ),
                    ],
                    [
                      html.span([class("truncate")], [html.text(label)]),
                      icons.chevron_right(
                        "w-3.5 h-3.5 shrink-0 opacity-50 transition-transform group-hover:translate-x-0.5 group-hover:opacity-100",
                      ),
                    ],
                  )
                }),
              ),
            ]),
          ]),
        ]),
      ]),
    ],
  )
}

fn install_tab_btn(
  active: Bool,
  tab: model.InstallTab,
  label: String,
) -> Element(Msg) {
  html.button(
    [
      attribute("type", "button"),
      attribute("role", "tab"),
      attribute(
        "aria-selected",
        case active {
          True -> "true"
          False -> "false"
        },
      ),
      event.on_click(SelectInstallTab(tab)),
      class(case active {
        True ->
          "px-3.5 py-2 rounded-[8px] text-[13px] font-semibold bg-white text-[#1D1922] shadow-[0_1px_2px_rgba(29,25,34,0.08)] cursor-pointer transition-colors"
        False ->
          "px-3.5 py-2 rounded-[8px] text-[13px] font-medium text-[#524C5A] hover:text-[#1D1922] cursor-pointer transition-colors"
      }),
    ],
    [html.text(label)],
  )
}

// ---------------------------------------------------------------------------
// 7. Footer (Official Glui S01 Logo + Local SSG Docs Links + Project Links)
// ---------------------------------------------------------------------------

fn footer_section(model: Model, c: Copy, docs_base: String) -> Element(Msg) {
  let home_url = case model.locale {
    En -> "/"
    Zh -> "/zh/"
  }

  html.footer([class("mt-8 border-t border-[#1D1922]/[0.08] bg-white/70")], [
    html.div([class("mx-auto max-w-[1200px] px-4 sm:px-6 lg:px-8 py-12")], [
      html.div([class("grid grid-cols-1 md:grid-cols-12 gap-8")], [
        html.div([class("md:col-span-5")], [
          html.a(
            [
              href(home_url),
              class("glui-brand inline-flex items-center gap-2.5"),
            ],
            [
              icons.glui_logo("footer", "w-7 h-7 text-[#1D1922] shrink-0"),
              html.span(
                [class("text-[17px] font-bold tracking-[-0.02em] text-[#1D1922]")],
                [html.text("Glui")],
              ),
            ],
          ),
          html.p(
            [
              class(
                "mt-3 text-[14px] leading-[1.65] text-[#524C5A] max-w-[38ch]",
              ),
            ],
            [html.text(c.footer_tagline)],
          ),
        ]),
        html.div([class("md:col-span-4")], [
          html.h3(
            [class("text-[13px] font-semibold text-[#1D1922] mb-3")],
            [html.text(c.footer_guides_heading)],
          ),
          html.ul([class("space-y-2 text-[13.5px]")], [
            html.li([], [
              html.a(
                [
                  href(docs_base <> "/"),
                  class("text-[#8C2D7D] font-semibold hover:text-[#B847A6]"),
                ],
                [html.text(c.footer_all_guides)],
              ),
            ]),
            ..list.map(c.footer_guides, fn(g) {
              let #(label, slug) = g
              html.li([], [
                html.a(
                  [
                    href(docs_base <> "/" <> slug <> "/"),
                    class(
                      "text-[#524C5A] hover:text-[#1D1922] transition-colors",
                    ),
                  ],
                  [html.text(label)],
                ),
              ])
            })
          ]),
        ]),
        html.div([class("md:col-span-3")], [
          html.h3(
            [class("text-[13px] font-semibold text-[#1D1922] mb-3")],
            [html.text(c.footer_project_heading)],
          ),
          html.ul(
            [class("space-y-2 text-[13.5px]")],
            list.map(c.footer_project_links, fn(item) {
              let #(label, suffix) = item
              html.li([], [
                html.a(
                  [
                    href(repo_url <> suffix),
                    target("_blank"),
                    rel("noopener noreferrer"),
                    class(
                      "text-[#524C5A] hover:text-[#1D1922] transition-colors",
                    ),
                  ],
                  [html.text(label)],
                ),
              ])
            }),
          ),
        ]),
      ]),
      html.div(
        [
          class(
            "mt-10 pt-6 border-t border-[#1D1922]/[0.07] text-[13px] text-[#716A7A]",
          ),
        ],
        [html.text(c.footer_license_note)],
      ),
    ]),
  ])
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn syn(cls: String, txt: String) -> Element(Msg) {
  html.span([class(cls)], [html.text(txt)])
}

fn copy_swap_icon(copied: Bool) -> Element(Msg) {
  let copy_cls = case copied {
    True -> "icon-swap-layer icon-swap-hidden"
    False -> "icon-swap-layer icon-swap-visible"
  }
  let check_cls = case copied {
    True -> "icon-swap-layer icon-swap-visible text-[#1E756B]"
    False -> "icon-swap-layer icon-swap-hidden text-[#1E756B]"
  }
  html.span([class("icon-swap")], [
    html.span([class(copy_cls)], [icons.copy("w-3.5 h-3.5")]),
    html.span([class(check_cls)], [icons.check("w-3.5 h-3.5")]),
  ])
}
