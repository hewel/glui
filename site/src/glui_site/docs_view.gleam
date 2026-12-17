import gleam/list
import gleam/option.{type Option, None, Some}
import glui_site/i18n.{type Locale, En, Zh}
import glui_site/icons
import glui_site/markdown.{type DocAst, type TocItem, RenderConfig}
import glui_site/model.{
  type Model, type Msg, CloseSearch, CopyCommand, CopyPermalink, NavigateTo,
  OpenSearch, SearchConfirm, SearchMove, SearchQueryChanged, ToggleMobileDocs,
  ToggleMobileToc,
}
import glui_site/route.{type GuideMeta, DocsArticleRoute}
import glui_site/search.{type SearchHit}
import lustre/attribute.{alt, attribute, class, href, id, placeholder, rel, src, target, value}
import lustre/element.{type Element}
import lustre/element/html
import lustre/event

const repo_url = "https://github.com/hewel/glui"

pub fn index_view(model: Model) -> Element(Msg) {
  let locale = model.locale
  let guides = route.all_guides()
  let prefix = route.docs_prefix(locale)

  let heading = case locale {
    En -> "Glui Documentation"
    Zh -> "Glui 技术文档"
  }
  let subtitle = case locale {
    En ->
      "Complete technical guides for architecture, compile-time reactivity, layered UI SDKs, explicit capability security, and cross-platform packaging."
    Zh ->
      "涵盖整体架构、编译期响应式、三层组件 SDK、显式权限模型、多语言与跨平台打包的完整站内文档。"
  }
  let read_label = case locale {
    En -> "Read guide"
    Zh -> "阅读指南"
  }

  html.div(
    [
      class(
        "mx-auto w-full max-w-[1360px] flex-1 px-4 sm:px-6 lg:px-8 py-8 lg:py-10 spa-page-enter",
      ),
    ],
    [
      mobile_docs_nav(model, None),
      html.div(
        [
          class(
            "grid grid-cols-1 lg:grid-cols-[240px_minmax(0,1fr)] gap-8 xl:gap-12 items-start",
          ),
        ],
        [
          docs_sidebar(locale, None),
          html.div([class("min-w-0")], [
            html.div([class("max-w-[82ch] mb-8")], [
              html.h1(
                [
                  class(
                    "text-3xl sm:text-[2.35rem] font-bold tracking-[-0.025em] text-[#1A1719] leading-[1.12]",
                  ),
                ],
                [html.text(heading)],
              ),
              html.p(
                [class("mt-3 text-[16px] leading-[1.65] text-[#544D51]")],
                [html.text(subtitle)],
              ),
              zh_english_notice(locale),
            ]),
            html.div(
              [class("grid grid-cols-1 sm:grid-cols-2 gap-4")],
              list.map(guides, fn(g) {
                html.a(
                  [
                    href(prefix <> "/" <> g.slug <> "/"),
                    class(
                      "fluent-card group flex flex-col justify-between p-5 text-left",
                    ),
                  ],
                  [
                    html.div([], [
                      html.div(
                        [class("flex items-center justify-between gap-3 mb-3.5")],
                        [
                          html.div(
                            [
                              class(
                                "duo-well w-10 h-10 rounded-[10px] border flex items-center justify-center shrink-0 "
                                <> guide_well_tone(g.icon),
                              ),
                            ],
                            [
                              html.img([
                                src("/icons/duotone/" <> g.icon <> ".svg"),
                                alt(""),
                                class("w-6 h-6 duo-icon duo-icon-lift"),
                              ]),
                            ],
                          ),
                          html.span(
                            [
                              class(
                                "font-mono text-[11px] font-medium text-[#736A6F]",
                              ),
                            ],
                            [html.text(route.guide_section(g, locale))],
                          ),
                        ],
                      ),
                      html.h2(
                        [
                          class(
                            "text-[17px] font-semibold tracking-[-0.01em] text-[#1A1719] group-hover:text-[#872B41] transition-colors",
                          ),
                        ],
                        [html.text(route.guide_title(g, locale))],
                      ),
                      html.p(
                        [
                          class(
                            "mt-2 text-[14px] leading-[1.6] text-[#544D51]",
                          ),
                        ],
                        [html.text(route.guide_summary(g, locale))],
                      ),
                    ]),
                    html.div(
                      [
                        class(
                          "mt-4 pt-3.5 border-t border-[#1A1719]/[0.06] flex items-center justify-between text-[13px] font-semibold text-[#872B41]",
                        ),
                      ],
                      [
                        html.span([], [html.text(read_label)]),
                        icons.arrow_right(
                          "w-4 h-4 transition-transform group-hover:translate-x-1",
                        ),
                      ],
                    ),
                  ],
                )
              }),
            ),
          ]),
        ],
      ),
    ],
  )
}

pub fn article_view(
  model: Model,
  guide: GuideMeta,
  ast: DocAst,
  copy_icon_fn: fn(Bool) -> Element(Msg),
) -> Element(Msg) {
  let locale = model.locale
  let prefix = route.docs_prefix(locale)
  let #(prev, next) = route.prev_next_guides(guide.slug)
  let docs_label = case locale {
    En -> "Docs"
    Zh -> "文档"
  }
  let edit_label = case locale {
    En -> "View source on GitHub"
    Zh -> "在 GitHub 查看原文"
  }
  let prev_label = case locale {
    En -> "Previous"
    Zh -> "上一篇"
  }
  let next_label = case locale {
    En -> "Next"
    Zh -> "下一篇"
  }
  let copy_label = case locale {
    En -> "Copy"
    Zh -> "复制"
  }
  let copied_label = case locale {
    En -> "Copied"
    Zh -> "已复制"
  }

  let render_cfg =
    RenderConfig(
      slug: guide.slug,
      docs_prefix: prefix,
      repo_url: repo_url,
      copied_id: model.copied_id,
      copy_label: copy_label,
      copied_label: copied_label,
      on_copy_code: fn(code_id, code) { CopyCommand(code_id, code) },
      on_copy_anchor: fn(slug) { CopyPermalink(slug) },
      copy_icon: copy_icon_fn,
    )

  let rendered_body = markdown.render_ast(ast, render_cfg)

  html.div(
    [
      class(
        "mx-auto w-full max-w-[1360px] flex-1 px-4 sm:px-6 lg:px-8 py-8 lg:py-10 spa-page-enter",
      ),
    ],
    [
      mobile_docs_nav(model, Some(guide.slug)),
      html.div(
        [
          class(
            "grid grid-cols-1 lg:grid-cols-[240px_minmax(0,1fr)] xl:grid-cols-[240px_minmax(0,1fr)_216px] gap-8 xl:gap-10 items-start",
          ),
        ],
        [
          docs_sidebar(locale, Some(guide.slug)),
          html.div([class("min-w-0")], [
            html.div([class("max-w-[82ch]")], [
              // Breadcrumb
              html.nav(
                [
                  attribute("aria-label", "Breadcrumb"),
                  class(
                    "flex flex-wrap items-center gap-1.5 text-[13px] text-[#736A6F] mb-4",
                  ),
                ],
                [
                  html.a(
                    [
                      href(prefix <> "/"),
                      class("hover:text-[#1A1719] transition-colors"),
                    ],
                    [html.text(docs_label)],
                  ),
                  icons.chevron_right("w-3.5 h-3.5 text-[#B5ADB1]"),
                  html.span([class("text-[#544D51]")], [
                    html.text(route.guide_section(guide, locale)),
                  ]),
                  icons.chevron_right("w-3.5 h-3.5 text-[#B5ADB1]"),
                  html.span([class("text-[#1A1719] font-medium")], [
                    html.text(route.guide_title(guide, locale)),
                  ]),
                ],
              ),
              // Title block
              html.div(
                [class("pb-6 mb-7 border-b border-[#1A1719]/[0.08]")],
                [
                  html.div([class("flex items-center gap-3.5")], [
                    html.div(
                      [
                        class(
                          "w-11 h-11 rounded-[12px] border flex items-center justify-center shrink-0 "
                          <> guide_well_tone(guide.icon),
                        ),
                      ],
                      [
                        html.img([
                          src("/icons/duotone/" <> guide.icon <> ".svg"),
                          alt(""),
                          class("w-6 h-6"),
                        ]),
                      ],
                    ),
                    html.h1(
                      [
                        class(
                          "text-[1.85rem] sm:text-[2.25rem] font-bold tracking-[-0.025em] text-[#1A1719] leading-[1.15]",
                        ),
                      ],
                      [html.text(ast.title)],
                    ),
                  ]),
                  html.div(
                    [
                      class(
                        "mt-4 flex flex-wrap items-center gap-3 text-[12.5px] text-[#736A6F]",
                      ),
                    ],
                    [
                      html.span(
                        [
                          class(
                            "font-mono px-2.5 py-0.5 rounded-md bg-[#F8EFF1] text-[#872B41] font-medium",
                          ),
                        ],
                        [html.text("docs/" <> guide.file)],
                      ),
                      html.a(
                        [
                          href(repo_url <> "/blob/main/docs/" <> guide.file),
                          target("_blank"),
                          rel("noopener noreferrer"),
                          class(
                            "inline-flex items-center gap-1 text-[#544D51] hover:text-[#872B41] transition-colors sm:ml-auto",
                          ),
                        ],
                        [
                          html.text(edit_label),
                          icons.external_link("w-3.5 h-3.5"),
                        ],
                      ),
                    ],
                  ),
                  zh_english_notice(locale),
                ],
              ),
              // Mobile / tablet collapsible in-page TOC (< xl)
              mobile_toc(model, ast.toc),
              // Rendered Markdown body (explicitly lang="en" for screen readers on /zh/docs/*)
              html.article(
                [attribute("lang", "en"), class("docs-prose")],
                rendered_body,
              ),
              // Prev / Next navigation
              html.nav(
                [
                  attribute("aria-label", "Guide pagination"),
                  class(
                    "mt-12 pt-6 border-t border-[#1A1719]/[0.08] grid grid-cols-1 sm:grid-cols-2 gap-3.5",
                  ),
                ],
                [
                  case prev {
                    Some(p) ->
                      html.a(
                        [
                          href(prefix <> "/" <> p.slug <> "/"),
                          class(
                            "fluent-card group p-4 flex flex-col items-start gap-1",
                          ),
                        ],
                        [
                          html.span(
                            [
                              class(
                                "inline-flex items-center gap-1 text-[12px] font-medium text-[#736A6F]",
                              ),
                            ],
                            [
                              icons.chevron_left("w-3.5 h-3.5"),
                              html.text(prev_label),
                            ],
                          ),
                          html.span(
                            [
                              class(
                                "text-[15px] font-semibold text-[#1A1719] group-hover:text-[#872B41] transition-colors",
                              ),
                            ],
                            [html.text(route.guide_title(p, locale))],
                          ),
                        ],
                      )
                    None -> html.div([], [])
                  },
                  case next {
                    Some(n) ->
                      html.a(
                        [
                          href(prefix <> "/" <> n.slug <> "/"),
                          class(
                            "fluent-card group p-4 flex flex-col items-end text-right gap-1",
                          ),
                        ],
                        [
                          html.span(
                            [
                              class(
                                "inline-flex items-center gap-1 text-[12px] font-medium text-[#736A6F]",
                              ),
                            ],
                            [
                              html.text(next_label),
                              icons.chevron_right("w-3.5 h-3.5"),
                            ],
                          ),
                          html.span(
                            [
                              class(
                                "text-[15px] font-semibold text-[#1A1719] group-hover:text-[#872B41] transition-colors",
                              ),
                            ],
                            [html.text(route.guide_title(n, locale))],
                          ),
                        ],
                      )
                    None -> html.div([], [])
                  },
                ],
              ),
            ]),
          ]),
          desktop_toc(locale, ast.toc, model.active_heading),
        ],
      ),
    ],
  )
}

pub fn not_found_view(model: Model, missing_path: String) -> Element(Msg) {
  let #(title, body, home_cta, docs_cta) = case model.locale {
    En -> #(
      "Page not found",
      "The requested path does not match any Glui page or documentation guide.",
      "Back to Home",
      "Browse Documentation",
    )
    Zh -> #(
      "页面未找到",
      "当前访问的路径不对应任何 Glui 官网页面或技术文档章节。",
      "返回首页",
      "浏览站内文档",
    )
  }

  html.section(
    [
      class(
        "mx-auto max-w-[720px] px-4 sm:px-6 lg:px-8 py-24 text-center spa-page-enter",
      ),
    ],
    [
      html.span(
        [
          class(
            "inline-block font-mono text-[12px] font-semibold px-2.5 py-1 rounded-md bg-[#F8EFF1] text-[#872B41] border border-[#A83B54]/15",
          ),
        ],
        [html.text("404 · " <> missing_path)],
      ),
      html.h1(
        [
          class(
            "mt-4 text-3xl sm:text-4xl font-bold tracking-[-0.025em] text-[#1A1719]",
          ),
        ],
        [html.text(title)],
      ),
      html.p([class("mt-3 text-[15.5px] leading-[1.65] text-[#544D51]")], [
        html.text(body),
      ]),
      html.div([class("mt-7 flex flex-wrap items-center justify-center gap-3")], [
        html.a(
          [
            href(route.home_path(model.locale)),
            class("fluent-btn fluent-btn-primary px-5"),
          ],
          [html.text(home_cta)],
        ),
        html.a(
          [
            href(route.docs_prefix(model.locale) <> "/"),
            class("fluent-btn fluent-btn-secondary px-5"),
          ],
          [icons.book_open("w-4 h-4"), html.text(docs_cta)],
        ),
      ]),
    ],
  )
}

// ---------------------------------------------------------------------------
// Instant Search Command Palette Modal (Cmd/Ctrl+K)
// ---------------------------------------------------------------------------

pub fn search_modal(model: Model) -> Element(Msg) {
  case model.search_open {
    False -> html.div([class("hidden")], [])
    True -> {
      let #(ph, empty_txt, nav_hint, close_hint) = case model.locale {
        En -> #(
          "Search guides, headings, APIs, CLI commands…",
          "No matching sections found. Try searching for reactivity, permissions, wgpu, or sqlite.",
          "↑↓ Navigate · ↵ Open",
          "Esc Close",
        )
        Zh -> #(
          "搜索文档标题、章节、API、CLI 命令…",
          "未找到匹配内容，试试搜索 reactivity、permissions、wgpu、sqlite 或 打包。",
          "↑↓ 选择 · ↵ 跳转",
          "Esc 关闭",
        )
      }

      html.div(
        [
          attribute("role", "dialog"),
          attribute("aria-modal", "true"),
          attribute("aria-label", "Search documentation"),
          class(
            "fixed inset-0 z-50 flex items-start justify-center px-4 pt-[11vh] pb-8",
          ),
        ],
        [
          // Backdrop overlay
          html.div(
            [
              event.on_click(CloseSearch),
              class(
                "fixed inset-0 bg-[#1A1719]/30 backdrop-blur-[4px] search-backdrop-enter",
              ),
            ],
            [],
          ),
          // Dialog card
          html.div(
            [
              class(
                "relative z-10 w-full max-w-[600px] rounded-[16px] bg-white border border-[#1A1719]/[0.12] shadow-[0_24px_64px_rgba(26,23,25,0.18)] overflow-hidden search-dialog-enter",
              ),
            ],
            [
              // Input row
              html.div(
                [
                  class(
                    "flex items-center gap-3 px-4 h-13 border-b border-[#1A1719]/[0.08]",
                  ),
                ],
                [
                  icons.search("w-4.5 h-4.5 text-[#A83B54] shrink-0"),
                  html.input([
                    id("glui-search-input"),
                    attribute("type", "text"),
                    attribute("role", "searchbox"),
                    attribute("autocomplete", "off"),
                    attribute("spellcheck", "false"),
                    placeholder(ph),
                    value(model.search_query),
                    event.on_input(SearchQueryChanged),
                    event.on_keydown(fn(key) {
                      case key {
                        "ArrowDown" -> SearchMove(1)
                        "ArrowUp" -> SearchMove(-1)
                        "Enter" -> SearchConfirm
                        "Escape" -> CloseSearch
                        _ -> SearchMove(0)
                      }
                    }),
                    class(
                      "w-full bg-transparent text-[15px] text-[#1A1719] placeholder:text-[#8E8489] focus:outline-none",
                    ),
                  ]),
                  html.button(
                    [
                      attribute("type", "button"),
                      event.on_click(CloseSearch),
                      class(
                        "shrink-0 p-1.5 rounded-lg text-[#736A6F] hover:text-[#1A1719] hover:bg-[#F3EFF0] cursor-pointer transition-colors",
                      ),
                    ],
                    [icons.close("w-4 h-4")],
                  ),
                ],
              ),
              // Results list
              html.div([class("max-h-[54vh] overflow-y-auto p-2")], [
                case model.search_results {
                  [] ->
                    html.p(
                      [
                        class(
                          "px-4 py-10 text-center text-[14px] text-[#736A6F]",
                        ),
                      ],
                      [html.text(empty_txt)],
                    )
                  hits ->
                    html.ul(
                      [attribute("role", "listbox"), class("space-y-1")],
                      list.index_map(hits, fn(hit, idx) {
                        search_result_row(
                          hit,
                          idx == model.search_selected,
                          model.locale,
                        )
                      }),
                    )
                },
              ]),
              // Footer hint bar
              html.div(
                [
                  class(
                    "px-4 py-2.5 bg-[#FAF8F8] border-t border-[#1A1719]/[0.07] flex items-center justify-between text-[12px] font-mono text-[#736A6F]",
                  ),
                ],
                [
                  html.span([], [html.text(nav_hint)]),
                  html.span([], [html.text(close_hint)]),
                ],
              ),
            ],
          ),
        ],
      )
    }
  }
}

fn search_result_row(
  hit: SearchHit,
  selected: Bool,
  locale: Locale,
) -> Element(Msg) {
  let target_path = route.to_path(locale, DocsArticleRoute(hit.guide.slug))
  let hash = case hit.heading_id {
    "" -> ""
    hid -> "#" <> hid
  }
  let row_cls = case selected {
    True ->
      "w-full text-left flex items-start gap-3 px-3 py-2.5 rounded-[10px] bg-[#F8EFF1] text-[#1A1719] cursor-pointer transition-colors"
    False ->
      "w-full text-left flex items-start gap-3 px-3 py-2.5 rounded-[10px] hover:bg-[#F3EFF0]/70 text-[#1A1719] cursor-pointer transition-colors"
  }
  let title_cls = case selected {
    True -> "text-[14px] font-semibold text-[#872B41] truncate"
    False -> "text-[14px] font-semibold text-[#1A1719] truncate"
  }

  html.li([attribute("role", "option")], [
    html.button(
      [
        attribute("type", "button"),
        event.on_click(NavigateTo(target_path, hash)),
        class(row_cls),
      ],
      [
        html.span(
          [
            class(
              "mt-0.5 shrink-0 "
              <> case selected {
                True -> "text-[#A83B54]"
                False -> "text-[#736A6F]"
              },
            ),
          ],
          [
            case hit.heading_id == "" {
              True -> guide_line_icon(hit.guide.slug, "w-4 h-4")
              False -> icons.hash_mark("w-4 h-4")
            },
          ],
        ),
        html.div([class("min-w-0 flex-1")], [
          html.div([class("flex items-center gap-2")], [
            html.span([class(title_cls)], [html.text(hit.heading)]),
            html.span(
              [
                class(
                  "font-mono text-[11px] text-[#736A6F] shrink-0 ml-auto",
                ),
              ],
              [
                html.text(case hit.heading_id == "" {
                  True -> route.guide_section(hit.guide, locale)
                  False -> route.guide_title(hit.guide, locale)
                }),
              ],
            ),
          ]),
          case hit.snippet == "" {
            True -> element.none()
            False ->
              html.p(
                [class("mt-0.5 text-[12.5px] text-[#544D51] line-clamp-2")],
                [html.text(hit.snippet)],
              )
          },
        ]),
      ],
    ),
  ])
}

// ---------------------------------------------------------------------------
// Sidebar, Mobile Nav, & Live Scroll-Spy TOC
// ---------------------------------------------------------------------------

fn zh_english_notice(locale: Locale) -> Element(Msg) {
  case locale {
    En -> element.none()
    Zh ->
      html.div(
        [
          class(
            "mt-4 px-3.5 py-2.5 rounded-[10px] bg-[#F8EFF1]/85 border border-[#A83B54]/16 text-[13px] leading-[1.55] text-[#872B41]",
          ),
        ],
        [
          html.text(
            "提示：仓库内的 9 篇深度技术指南正文目前以英文维护，侧栏目录、搜索与页面导航已提供中文索引。",
          ),
        ],
      )
  }
}

fn docs_sidebar(locale: Locale, current_slug: Option(String)) -> Element(Msg) {
  let guides = route.all_guides()
  let prefix = route.docs_prefix(locale)
  let #(overview_label, search_label) = case locale {
    En -> #("All Guides", "Search docs…")
    Zh -> #("文档总览", "搜索文档…")
  }
  let overview_active = option.is_none(current_slug)

  html.aside(
    [
      attribute("aria-label", "Documentation navigation"),
      class(
        "hidden lg:block sticky top-24 max-h-[calc(100vh-7rem)] overflow-y-auto pr-2",
      ),
    ],
    [
      // Quick search trigger inside docs sidebar
      html.button(
        [
          attribute("type", "button"),
          event.on_click(OpenSearch),
          class(
            "w-full mb-3.5 flex items-center justify-between gap-2 px-3 py-2 rounded-[10px] bg-white border border-[#1A1719]/[0.09] hover:border-[#A83B54]/35 text-[13px] text-[#736A6F] hover:text-[#1A1719] shadow-[0_1px_2px_rgba(26,23,25,0.03)] cursor-pointer transition-colors",
          ),
        ],
        [
          html.span([class("inline-flex items-center gap-2 truncate")], [
            icons.search("w-3.5 h-3.5 shrink-0"),
            html.span([class("truncate")], [html.text(search_label)]),
          ]),
          html.kbd(
            [
              class(
                "font-mono text-[10.5px] px-1.5 py-0.5 rounded bg-[#F3EFF0] text-[#544D51] shrink-0",
              ),
            ],
            [html.text("⌘K")],
          ),
        ],
      ),
      html.nav([class("space-y-1")], [
        html.a(
          [
            href(prefix <> "/"),
            class(sidebar_link_class(overview_active)),
          ],
          [
            icons.book_open("w-4 h-4 shrink-0"),
            html.span([], [html.text(overview_label)]),
          ],
        ),
        html.div([class("my-3 border-t border-[#1A1719]/[0.07]")], []),
        ..list.map(guides, fn(g) {
          let active = current_slug == Some(g.slug)
          html.a(
            [
              href(prefix <> "/" <> g.slug <> "/"),
              class(sidebar_link_class(active)),
            ],
            [
              guide_line_icon(g.slug, "w-4 h-4 shrink-0"),
              html.span([class("truncate")], [
                html.text(route.guide_title(g, locale)),
              ]),
            ],
          )
        })
      ]),
    ],
  )
}

fn sidebar_link_class(active: Bool) -> String {
  case active {
    True ->
      "docs-nav-item docs-nav-item-active flex items-center gap-2.5 px-3 py-2 rounded-[10px] text-[14px] font-semibold text-[#872B41] bg-[#F8EFF1]"
    False ->
      "docs-nav-item flex items-center gap-2.5 px-3 py-2 rounded-[10px] text-[14px] font-medium text-[#544D51] hover:text-[#1A1719] hover:bg-[#1A1719]/[0.04] transition-colors"
  }
}

fn mobile_docs_nav(model: Model, current_slug: Option(String)) -> Element(Msg) {
  let locale = model.locale
  let guides = route.all_guides()
  let prefix = route.docs_prefix(locale)
  let #(menu_label, overview_label) = case locale {
    En -> #("Browse documentation guides", "All Guides")
    Zh -> #("浏览全部文档章节", "文档总览")
  }

  html.div(
    [
      class(
        "lg:hidden mb-6 rounded-[12px] bg-white border border-[#1A1719]/[0.08] overflow-hidden",
      ),
    ],
    [
      html.button(
        [
          attribute("type", "button"),
          attribute(
            "aria-expanded",
            case model.mobile_docs_open {
              True -> "true"
              False -> "false"
            },
          ),
          event.on_click(ToggleMobileDocs),
          class(
            "w-full px-4 py-3 text-[14px] font-semibold text-[#1A1719] cursor-pointer flex items-center justify-between",
          ),
        ],
        [
          html.span([class("inline-flex items-center gap-2")], [
            icons.book_open("w-4 h-4 text-[#A83B54]"),
            html.text(menu_label),
          ]),
          icons.chevron_right(
            "w-4 h-4 text-[#736A6F] transition-transform "
            <> case model.mobile_docs_open {
              True -> "rotate-90"
              False -> ""
            },
          ),
        ],
      ),
      case model.mobile_docs_open {
        False -> html.div([class("hidden")], [])
        True ->
          html.div(
            [
              class(
                "px-2 pb-2 pt-1 border-t border-[#1A1719]/[0.06] space-y-0.5",
              ),
            ],
            [
              html.a(
                [
                  href(prefix <> "/"),
                  class(sidebar_link_class(option.is_none(current_slug))),
                ],
                [html.text(overview_label)],
              ),
              ..list.map(guides, fn(g) {
                html.a(
                  [
                    href(prefix <> "/" <> g.slug <> "/"),
                    class(sidebar_link_class(current_slug == Some(g.slug))),
                  ],
                  [html.text(route.guide_title(g, locale))],
                )
              })
            ],
          )
      },
    ],
  )
}

fn mobile_toc(model: Model, items: List(TocItem)) -> Element(Msg) {
  case items {
    [] -> element.none()
    _ -> {
      let heading = case model.locale {
        En -> "On this page"
        Zh -> "本页目录"
      }
      html.div(
        [
          class(
            "xl:hidden mb-6 rounded-[12px] bg-[#FAF8F8] border border-[#1A1719]/[0.08] overflow-hidden",
          ),
        ],
        [
          html.button(
            [
              attribute("type", "button"),
              event.on_click(ToggleMobileToc),
              class(
                "w-full px-4 py-2.5 text-[13px] font-semibold text-[#1A1719] cursor-pointer flex items-center justify-between",
              ),
            ],
            [
              html.text(heading),
              icons.chevron_right(
                "w-4 h-4 text-[#736A6F] transition-transform "
                <> case model.mobile_toc_open {
                  True -> "rotate-90"
                  False -> ""
                },
              ),
            ],
          ),
          case model.mobile_toc_open {
            False -> html.div([class("hidden")], [])
            True ->
              html.ul(
                [
                  class(
                    "px-4 pb-3 pt-1 border-t border-[#1A1719]/[0.06] space-y-1.5 text-[13px]",
                  ),
                ],
                list.map(items, fn(item) {
                  let active = item.id == model.active_heading
                  let indent = case item.level {
                    3 -> "pl-3"
                    _ -> ""
                  }
                  let tone = case active {
                    True -> "font-semibold text-[#872B41]"
                    False -> "text-[#544D51] hover:text-[#872B41]"
                  }
                  html.li([], [
                    html.a(
                      [
                        href("#" <> item.id),
                        class("block py-0.5 leading-[1.45] " <> indent <> " " <> tone),
                      ],
                      [html.text(item.text)],
                    ),
                  ])
                }),
              )
          },
        ],
      )
    }
  }
}

fn desktop_toc(
  locale: Locale,
  items: List(TocItem),
  active_heading: String,
) -> Element(Msg) {
  let heading = case locale {
    En -> "On this page"
    Zh -> "本页目录"
  }

  case items {
    [] -> html.div([class("hidden xl:block")], [])
    _ ->
      html.aside(
        [
          attribute("aria-label", heading),
          class(
            "hidden xl:block sticky top-24 max-h-[calc(100vh-7rem)] overflow-y-auto",
          ),
        ],
        [
          html.p(
            [class("text-[12px] font-semibold text-[#1A1719] mb-3 pl-3.5")],
            [html.text(heading)],
          ),
          html.ul(
            [class("space-y-1 text-[13px] border-l border-[#1A1719]/[0.09]")],
            list.map(items, fn(item) {
              let active = item.id == active_heading
              let pad = case item.level {
                3 -> "pl-6"
                _ -> "pl-3.5"
              }
              let state_cls = case active {
                True ->
                  "docs-toc-active font-semibold text-[#872B41]"
                False ->
                  "text-[#544D51] hover:text-[#1A1719]"
              }
              html.li([], [
                html.a(
                  [
                    href("#" <> item.id),
                    class(
                      "docs-toc-link block py-1 leading-[1.42] transition-colors "
                      <> pad
                      <> " "
                      <> state_cls,
                    ),
                  ],
                  [html.text(item.text)],
                ),
              ])
            }),
          ),
        ],
      )
  }
}

fn guide_well_tone(icon: String) -> String {
  case icon {
    "zap" | "cpu" | "book-open" | "sparkles" ->
      "bg-[#F8EFF1] border-[#A83B54]/15"
    "shield" | "globe" | "terminal" | "package" ->
      "bg-[#EAF4F3] border-[#257069]/15"
    _ -> "bg-[#F3EFF0] border-[#4B4347]/14"
  }
}

fn guide_line_icon(slug: String, classes: String) -> Element(Msg) {
  case slug {
    "getting-started" -> icons.sparkles(classes)
    "architecture" -> icons.layers(classes)
    "reactivity" -> icons.zap(classes)
    "components" -> icons.app_window(classes)
    "effects-and-security" -> icons.shield(classes)
    "i18n" -> icons.globe(classes)
    "testing-and-debugging" -> icons.terminal(classes)
    "web" -> icons.code(classes)
    "distribution" -> icons.package_box(classes)
    _ -> icons.file_text(classes)
  }
}
