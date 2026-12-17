import gleam/list
import gleam/option.{type Option, None, Some}
import glui_site/i18n.{type Locale, En, Zh}
import glui_site/icons
import lustre/attribute.{alt, attribute, class, href, rel, src, target}
import lustre/element.{type Element}
import lustre/element/html
import markdown.{type ParsedDoc, type TocItem}

const repo_url = "https://github.com/hewel/glui"

pub type GuideMeta {
  GuideMeta(
    slug: String,
    file: String,
    icon: String,
    section_en: String,
    section_zh: String,
    title_en: String,
    title_zh: String,
    summary_en: String,
    summary_zh: String,
  )
}

pub fn all_guides() -> List(GuideMeta) {
  [
    GuideMeta(
      slug: "architecture",
      file: "architecture.md",
      icon: "layers",
      section_en: "Core",
      section_zh: "核心架构",
      title_en: "Architecture",
      title_zh: "架构概览",
      summary_en: "End-to-end compilation from GLUI_ENTRY modules to compact bytecode and native or WASM hosts.",
      summary_zh: "从 GLUI_ENTRY 模块编译为紧凑字节码并在原生桌面或浏览器宿主中执行的完整架构。",
    ),
    GuideMeta(
      slug: "reactivity",
      file: "reactivity.md",
      icon: "zap",
      section_en: "Core",
      section_zh: "核心架构",
      title_en: "Compile-Time Reactivity",
      title_zh: "编译期响应式",
      summary_en: "How gluic extracts SubTemplates, Derived slots, Branch arms, Keyed rows, and static read sets without runtime signals.",
      summary_zh: "解析 gluic 如何在无运行时 Signal 的前提下提取静态模板、Derived 槽位、Branch 与 Keyed 列表。",
    ),
    GuideMeta(
      slug: "components",
      file: "components.md",
      icon: "app-windows",
      section_en: "UI SDK",
      section_zh: "组件开发",
      title_en: "Components & Headless",
      title_zh: "组件与无样式原语",
      summary_en: "Layered composition across core glui nodes, 26 headless interaction primitives, and 48 glui_shadcn widgets.",
      summary_zh: "核心节点、26 个无样式交互原语（glui/headless/*）与 48 个 glui_shadcn 组件的分层组合指南。",
    ),
    GuideMeta(
      slug: "effects-and-security",
      file: "effects-and-security.md",
      icon: "shield",
      section_en: "Platform",
      section_zh: "平台能力",
      title_en: "Effects & Permissions",
      title_zh: "副作用与权限安全",
      summary_en: "Elm-style Effect and Subscription APIs, compile-time pub const permissions, HostRegistry, and HostedSurface.",
      summary_zh: "Elm 风格副作用与订阅 API、编译期权限清单校验，以及 HostRegistry 与 HostedSurface 扩展机制。",
    ),
    GuideMeta(
      slug: "i18n",
      file: "i18n.md",
      icon: "globe",
      section_en: "Platform",
      section_zh: "平台能力",
      title_en: "Internationalization",
      title_zh: "Fluent 多语言",
      summary_en: "Compile-time Fluent (.ftl) codegen, BCP-47 locale negotiation, CLDR pluralization, and automatic RTL layout.",
      summary_zh: "从 Fluent (.ftl) 生成类型安全 Gleam 模块，支持 BCP-47 协商、CLDR 复数规则与自动 RTL 布局。",
    ),
    GuideMeta(
      slug: "testing-and-debugging",
      file: "testing-and-debugging.md",
      icon: "terminal",
      section_en: "Tooling",
      section_zh: "工具与质量",
      title_en: "Testing & DevTools",
      title_zh: "测试、调试与性能",
      summary_en: "F12 inspector with 64-frame time-travel replay, headless .smoke tests, NDJSON IPC, and GLUI_PERF profiling.",
      summary_zh: "F12 64 帧时间旅行调试器、无头 .smoke 自动化测试、只读 IPC 检视接口与性能基准分析。",
    ),
    GuideMeta(
      slug: "web",
      file: "web.md",
      icon: "code",
      section_en: "Delivery",
      section_zh: "构建与交付",
      title_en: "Web WASM Target",
      title_zh: "Web WASM 目标",
      summary_en: "Compiling and running Gleam apps directly in the browser with glui-runtime-web and glui-compiler-wasm.",
      summary_zh: "基于 glui-runtime-web 与 glui-compiler-wasm 在浏览器中编译并运行 Glui 展示页与在线演练场。",
    ),
    GuideMeta(
      slug: "distribution",
      file: "distribution.md",
      icon: "package",
      section_en: "Delivery",
      section_zh: "构建与交付",
      title_en: "Distribution & Packaging",
      title_zh: "构建与分发打包",
      summary_en: "Installing the precompiled Linux x86_64 SDK, building from source, and packaging single binaries or OS installers.",
      summary_zh: "安装预编译 Linux x86_64 SDK、从源码构建以及打包独立二进制文件与桌面安装包。",
    ),
  ]
}

pub fn guide_title(guide: GuideMeta, locale: Locale) -> String {
  case locale {
    En -> guide.title_en
    Zh -> guide.title_zh
  }
}

pub fn guide_summary(guide: GuideMeta, locale: Locale) -> String {
  case locale {
    En -> guide.summary_en
    Zh -> guide.summary_zh
  }
}

pub fn guide_section(guide: GuideMeta, locale: Locale) -> String {
  case locale {
    En -> guide.section_en
    Zh -> guide.section_zh
  }
}

pub fn docs_prefix(locale: Locale) -> String {
  case locale {
    En -> "/docs"
    Zh -> "/zh/docs"
  }
}

fn home_href(locale: Locale) -> String {
  case locale {
    En -> "/"
    Zh -> "/zh/"
  }
}

fn switch_href(locale: Locale, slug: Option(String)) -> String {
  let target_prefix = case locale {
    En -> "/zh/docs"
    Zh -> "/docs"
  }
  case slug {
    None -> target_prefix <> "/"
    Some(s) -> target_prefix <> "/" <> s <> "/"
  }
}

pub fn index_view(locale: Locale) -> Element(msg) {
  let guides = all_guides()
  let prefix = docs_prefix(locale)

  let heading = case locale {
    En -> "Glui Documentation"
    Zh -> "Glui 技术文档"
  }
  let subtitle = case locale {
    En ->
      "Complete technical guides for architecture, compile-time reactivity, layered UI SDKs, explicit capability security, and cross-platform packaging."
    Zh ->
      "涵盖整体架构、编译期响应式、三层组件 SDK、显式权限模型、多语言与跨平台打包的完整站内静态文档。"
  }
  let read_label = case locale {
    En -> "Read guide"
    Zh -> "阅读指南"
  }

  html.div([class("prism-backdrop min-h-screen flex flex-col")], [
    docs_header(locale, None),
    html.div(
      [
        class(
          "mx-auto w-full max-w-[1360px] flex-1 px-4 sm:px-6 lg:px-8 py-8 lg:py-10",
        ),
      ],
      [
        mobile_docs_nav(locale, None),
        html.div(
          [
            class(
              "grid grid-cols-1 lg:grid-cols-[240px_minmax(0,1fr)] gap-8 xl:gap-12 items-start",
            ),
          ],
          [
            docs_sidebar(locale, None),
            html.main([class("min-w-0")], [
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
                  [
                    class(
                      "mt-3 text-[16px] leading-[1.65] text-[#544D51]",
                    ),
                  ],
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
                              [html.text(guide_section(g, locale))],
                            ),
                          ],
                        ),
                        html.h2(
                          [
                            class(
                              "text-[17px] font-semibold tracking-[-0.01em] text-[#1A1719] group-hover:text-[#872B41] transition-colors",
                            ),
                          ],
                          [html.text(guide_title(g, locale))],
                        ),
                        html.p(
                          [
                            class(
                              "mt-2 text-[14px] leading-[1.6] text-[#544D51]",
                            ),
                          ],
                          [html.text(guide_summary(g, locale))],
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
    ),
    docs_footer(locale),
  ])
}

pub fn article_view(
  locale: Locale,
  guide: GuideMeta,
  parsed: ParsedDoc(msg),
  prev: Option(GuideMeta),
  next: Option(GuideMeta),
) -> Element(msg) {
  let prefix = docs_prefix(locale)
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

  html.div([class("prism-backdrop min-h-screen flex flex-col")], [
    docs_header(locale, Some(guide.slug)),
    html.div(
      [
        class(
          "mx-auto w-full max-w-[1360px] flex-1 px-4 sm:px-6 lg:px-8 py-8 lg:py-10",
        ),
      ],
      [
        mobile_docs_nav(locale, Some(guide.slug)),
        html.div(
          [
            class(
              "grid grid-cols-1 lg:grid-cols-[236px_minmax(0,1fr)] xl:grid-cols-[236px_minmax(0,1fr)_208px] gap-8 xl:gap-10 items-start",
            ),
          ],
          [
            docs_sidebar(locale, Some(guide.slug)),
            html.main([class("min-w-0")], [
              html.div([class("max-w-[82ch]")], [
                // Breadcrumb + metadata bar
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
                      html.text(guide_section(guide, locale)),
                    ]),
                    icons.chevron_right("w-3.5 h-3.5 text-[#B5ADB1]"),
                    html.span([class("text-[#1A1719] font-medium")], [
                      html.text(guide_title(guide, locale)),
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
                        [html.text(parsed.title)],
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
                // Rendered Markdown body
                html.article([class("docs-prose")], parsed.body),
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
                              [html.text(guide_title(p, locale))],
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
                              [html.text(guide_title(n, locale))],
                            ),
                          ],
                        )
                      None -> html.div([], [])
                    },
                  ],
                ),
              ]),
            ]),
            docs_toc(locale, parsed.toc),
          ],
        ),
      ],
    ),
    docs_footer(locale),
  ])
}

fn zh_english_notice(locale: Locale) -> Element(msg) {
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
            "提示：仓库内的 8 篇深度技术指南正文目前以英文维护，侧栏目录与页面导航已提供中文索引。",
          ),
        ],
      )
  }
}

fn docs_header(locale: Locale, current_slug: Option(String)) -> Element(msg) {
  let home_label = case locale {
    En -> "Home"
    Zh -> "首页"
  }
  let docs_label = case locale {
    En -> "Docs"
    Zh -> "文档"
  }
  let prefix = docs_prefix(locale)
  let other_href = switch_href(locale, current_slug)

  html.header([class("sticky top-0 z-30 fluent-topbar")], [
    html.div(
      [
        class(
          "mx-auto max-w-[1360px] px-4 sm:px-6 lg:px-8 h-16 flex items-center justify-between gap-4",
        ),
      ],
      [
        html.div([class("flex items-center gap-6")], [
          html.a(
            [
              href(home_href(locale)),
              class("glui-brand inline-flex items-center gap-2.5"),
            ],
            [
              icons.glui_logo("docs-nav", "w-8 h-8 text-[#1A1719] shrink-0"),
              html.span(
                [
                  class(
                    "text-[18px] font-bold tracking-[-0.025em] text-[#1A1719]",
                  ),
                ],
                [html.text("Glui")],
              ),
              html.span(
                [
                  class(
                    "font-mono text-[11px] font-medium px-2 py-0.5 rounded-md bg-[#F8EFF1] text-[#872B41] border border-[#A83B54]/15",
                  ),
                ],
                [html.text("v0.3.0")],
              ),
            ],
          ),
          html.nav(
            [
              attribute("aria-label", "Primary"),
              class("hidden sm:flex items-center gap-1"),
            ],
            [
              html.a(
                [
                  href(home_href(locale)),
                  class(
                    "px-3 py-1.5 rounded-lg text-[14px] font-medium text-[#544D51] hover:text-[#1A1719] hover:bg-[#1A1719]/[0.045] transition-colors",
                  ),
                ],
                [html.text(home_label)],
              ),
              html.a(
                [
                  href(prefix <> "/"),
                  class(
                    "px-3 py-1.5 rounded-lg text-[14px] font-semibold text-[#872B41] bg-[#F8EFF1]",
                  ),
                ],
                [html.text(docs_label)],
              ),
            ],
          ),
        ]),
        html.div([class("flex items-center gap-2.5")], [
          html.div(
            [
              class(
                "inline-flex items-center rounded-lg bg-[#1A1719]/[0.05] p-0.5 text-[12.5px] font-medium",
              ),
            ],
            [
              case locale {
                En ->
                  html.span(
                    [
                      class(
                        "px-2.5 py-1 rounded-[6px] bg-white text-[#1A1719] shadow-[0_1px_2px_rgba(26,23,25,0.08)]",
                      ),
                    ],
                    [html.text("EN")],
                  )
                Zh ->
                  html.a(
                    [
                      href(other_href),
                      class(
                        "px-2.5 py-1 rounded-[6px] text-[#544D51] hover:text-[#1A1719] transition-colors",
                      ),
                    ],
                    [html.text("EN")],
                  )
              },
              case locale {
                Zh ->
                  html.span(
                    [
                      class(
                        "px-2.5 py-1 rounded-[6px] bg-white text-[#1A1719] shadow-[0_1px_2px_rgba(26,23,25,0.08)]",
                      ),
                    ],
                    [html.text("中文")],
                  )
                En ->
                  html.a(
                    [
                      href(other_href),
                      class(
                        "px-2.5 py-1 rounded-[6px] text-[#544D51] hover:text-[#1A1719] transition-colors",
                      ),
                    ],
                    [html.text("中文")],
                  )
              },
            ],
          ),
          html.a(
            [
              href(repo_url),
              target("_blank"),
              rel("noopener noreferrer"),
              class(
                "inline-flex items-center gap-1.5 h-9 px-3 rounded-lg text-[13.5px] font-medium text-[#1A1719] bg-white/80 border border-[#1A1719]/[0.1] hover:bg-white hover:border-[#1A1719]/[0.2] transition-colors",
              ),
            ],
            [
              icons.github("w-4 h-4"),
              html.span([class("hidden sm:inline")], [html.text("GitHub")]),
            ],
          ),
        ]),
      ],
    ),
  ])
}

fn docs_sidebar(locale: Locale, current_slug: Option(String)) -> Element(msg) {
  let guides = all_guides()
  let prefix = docs_prefix(locale)
  let overview_label = case locale {
    En -> "All Guides"
    Zh -> "文档总览"
  }
  let overview_active = option.is_none(current_slug)

  html.aside(
    [
      attribute("aria-label", "Documentation navigation"),
      class("hidden lg:block sticky top-24 max-h-[calc(100vh-7rem)] overflow-y-auto pr-2"),
    ],
    [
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
                html.text(guide_title(g, locale)),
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

fn mobile_docs_nav(locale: Locale, current_slug: Option(String)) -> Element(msg) {
  let guides = all_guides()
  let prefix = docs_prefix(locale)
  let menu_label = case locale {
    En -> "Browse documentation guides"
    Zh -> "浏览全部文档章节"
  }
  let overview_label = case locale {
    En -> "All Guides"
    Zh -> "文档总览"
  }

  html.details(
    [
      class(
        "lg:hidden mb-6 rounded-[12px] bg-white border border-[#1A1719]/[0.08] overflow-hidden",
      ),
    ],
    [
      html.summary(
        [
          class(
            "px-4 py-3 text-[14px] font-semibold text-[#1A1719] cursor-pointer flex items-center justify-between list-none",
          ),
        ],
        [
          html.span([class("inline-flex items-center gap-2")], [
            icons.book_open("w-4 h-4 text-[#A83B54]"),
            html.text(menu_label),
          ]),
          icons.chevron_right("w-4 h-4 text-[#736A6F]"),
        ],
      ),
      html.div(
        [class("px-2 pb-2 pt-1 border-t border-[#1A1719]/[0.06] space-y-0.5")],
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
              [html.text(guide_title(g, locale))],
            )
          })
        ],
      ),
    ],
  )
}

fn docs_toc(locale: Locale, items: List(TocItem)) -> Element(msg) {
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
            "hidden xl:block sticky top-24 max-h-[calc(100vh-7rem)] overflow-y-auto pl-4 border-l border-[#1A1719]/[0.08]",
          ),
        ],
        [
          html.p(
            [class("text-[12px] font-semibold text-[#1A1719] mb-3")],
            [html.text(heading)],
          ),
          html.ul(
            [class("space-y-1.5 text-[13px]")],
            list.map(items, fn(item) {
              let pad = case item.level {
                3 -> "pl-3 text-[#736A6F]"
                _ -> "text-[#544D51]"
              }
              html.li([], [
                html.a(
                  [
                    href("#" <> item.id),
                    class(
                      "block py-0.5 leading-[1.45] hover:text-[#872B41] transition-colors "
                      <> pad,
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

fn docs_footer(locale: Locale) -> Element(msg) {
  let note = case locale {
    En -> "Glui v0.3.0 · Apache-2.0 · Static documentation built with Lustre & Gleam."
    Zh -> "Glui v0.3.0 · Apache-2.0 · 由 Lustre 与 Gleam 静态生成。"
  }
  let home_label = case locale {
    En -> "Back to home"
    Zh -> "返回首页"
  }

  html.footer(
    [class("mt-12 border-t border-[#1A1719]/[0.08] bg-white/60")],
    [
      html.div(
        [
          class(
            "mx-auto max-w-[1360px] px-4 sm:px-6 lg:px-8 py-6 flex flex-col sm:flex-row items-start sm:items-center justify-between gap-3 text-[13px] text-[#736A6F]",
          ),
        ],
        [
          html.p([], [html.text(note)]),
          html.div([class("flex items-center gap-5")], [
            html.a(
              [
                href(home_href(locale)),
                class("hover:text-[#1A1719] transition-colors"),
              ],
              [html.text(home_label)],
            ),
            html.a(
              [
                href(repo_url),
                target("_blank"),
                rel("noopener noreferrer"),
                class("hover:text-[#1A1719] transition-colors"),
              ],
              [html.text("GitHub")],
            ),
          ]),
        ],
      ),
    ],
  )
}

fn guide_well_tone(icon: String) -> String {
  case icon {
    "zap" | "cpu" | "book-open" -> "bg-[#F8EFF1] border-[#A83B54]/15"
    "shield" | "globe" | "terminal" | "package" ->
      "bg-[#EAF4F3] border-[#257069]/15"
    _ -> "bg-[#F3EFF0] border-[#4B4347]/14"
  }
}

fn guide_line_icon(slug: String, classes: String) -> Element(msg) {
  case slug {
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
