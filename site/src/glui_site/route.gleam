import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/string
import glui_site/i18n.{type Locale, En, Zh}

pub type Route {
  HomeRoute
  DocsIndexRoute
  DocsArticleRoute(slug: String)
  NotFoundRoute(path: String)
}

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
      slug: "getting-started",
      file: "getting-started.md",
      icon: "sparkles",
      section_en: "Start",
      section_zh: "快速开始",
      title_en: "Getting Started",
      title_zh: "快速开始",
      summary_en: "Install the SDK or build from source, scaffold your first app with glui new, run dev hot reload, smoke tests, and package a binary.",
      summary_zh: "安装预编译 SDK 或源码构建，使用 glui new 创建第一个桌面应用、体验热重载、运行无头测试并打包独立二进制。",
    ),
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
      summary_en: "Layered composition across core glui nodes, 26 headless interaction primitives, 45 glui_shadcn widgets, and declarative motion.",
      summary_zh: "核心节点、26 个无样式交互原语（glui/headless/*）、45 个 glui_shadcn 预设组件与声明式动效的组合指南。",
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

pub fn find_guide(slug: String) -> Option(GuideMeta) {
  all_guides()
  |> list.find(fn(g) { g.slug == slug })
  |> option.from_result
}

pub fn prev_next_guides(
  slug: String,
) -> #(Option(GuideMeta), Option(GuideMeta)) {
  find_neighbors(all_guides(), slug, None)
}

fn find_neighbors(
  guides: List(GuideMeta),
  slug: String,
  prev: Option(GuideMeta),
) -> #(Option(GuideMeta), Option(GuideMeta)) {
  case guides {
    [] -> #(None, None)
    [current, ..rest] if current.slug == slug -> {
      let next = case rest {
        [n, ..] -> Some(n)
        [] -> None
      }
      #(prev, next)
    }
    [current, ..rest] -> find_neighbors(rest, slug, Some(current))
  }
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

pub fn home_path(locale: Locale) -> String {
  case locale {
    En -> "/"
    Zh -> "/zh/"
  }
}

pub fn docs_prefix(locale: Locale) -> String {
  case locale {
    En -> "/docs"
    Zh -> "/zh/docs"
  }
}

pub fn to_path(locale: Locale, route: Route) -> String {
  case route {
    HomeRoute -> home_path(locale)
    DocsIndexRoute -> docs_prefix(locale) <> "/"
    DocsArticleRoute(slug) -> docs_prefix(locale) <> "/" <> slug <> "/"
    NotFoundRoute(raw) -> raw
  }
}

pub fn parse_path(pathname: String) -> #(Locale, Route) {
  let clean =
    pathname
    |> string.split("?")
    |> list.first
    |> option.from_result
    |> option.unwrap(pathname)

  let segments =
    clean
    |> string.split("/")
    |> list.filter(fn(seg) { seg != "" && seg != "index.html" })

  case segments {
    [] -> #(En, HomeRoute)
    ["zh"] -> #(Zh, HomeRoute)
    ["docs"] -> #(En, DocsIndexRoute)
    ["zh", "docs"] -> #(Zh, DocsIndexRoute)
    ["docs", slug] ->
      case find_guide(slug) {
        Some(_) -> #(En, DocsArticleRoute(slug))
        None -> #(En, NotFoundRoute(clean))
      }
    ["zh", "docs", slug] ->
      case find_guide(slug) {
        Some(_) -> #(Zh, DocsArticleRoute(slug))
        None -> #(Zh, NotFoundRoute(clean))
      }
    ["zh", ..] -> #(Zh, NotFoundRoute(clean))
    _ -> #(En, NotFoundRoute(clean))
  }
}

pub fn page_head(locale: Locale, route: Route) -> #(String, String) {
  let c = i18n.get(locale)
  case route {
    HomeRoute -> #(c.meta_title, c.meta_description)
    DocsIndexRoute ->
      case locale {
        En -> #(
          "Documentation — Glui",
          "Official Glui documentation: architecture, compile-time reactivity, components, effects & permissions, i18n, DevTools, Web WASM, and distribution.",
        )
        Zh -> #(
          "技术文档 — Glui",
          "Glui 官方技术文档：架构概览、编译期响应式、组件库、权限安全、多语言、调试测试、Web WASM 与分发打包。",
        )
      }
    DocsArticleRoute(slug) ->
      case find_guide(slug) {
        Some(guide) -> #(
          guide_title(guide, locale) <> " — Glui Docs",
          guide_summary(guide, locale),
        )
        None -> #(c.meta_title, c.meta_description)
      }
    NotFoundRoute(_) ->
      case locale {
        En -> #("Page not found — Glui", c.meta_description)
        Zh -> #("页面未找到 — Glui", c.meta_description)
      }
  }
}
