import docs_page.{type GuideMeta}
import gleam/int
import gleam/io
import gleam/list
import gleam/option.{type Option, None, Some}
import gleam/result
import glui_site/i18n.{type Locale, En, Zh}
import glui_site/model
import glui_site/view
import lustre/attribute.{attribute, charset, content, href, name, rel, src, type_}
import lustre/element.{type Element}
import lustre/element/html
import markdown
import simplifile

const out_dir = "dist"

const static_dir = "priv/static"

const docs_source_dir = "../docs"

const repo_url = "https://github.com/hewel/glui"

const favicon_href = "/icons/glui.svg"

const docs_copy_script = "document.addEventListener('click',function(e){var btn=e.target.closest('[data-copy-code]');if(!btn)return;var code=btn.getAttribute('data-copy-code')||'';var done=function(){var prev=btn.textContent;btn.textContent='Copied';btn.setAttribute('data-copied','true');setTimeout(function(){btn.textContent=prev;btn.removeAttribute('data-copied');},1600);};if(navigator.clipboard&&navigator.clipboard.writeText){navigator.clipboard.writeText(code).then(done).catch(done);}else{var t=document.createElement('textarea');t.value=code;t.style.position='fixed';t.style.opacity='0';document.body.appendChild(t);t.select();try{document.execCommand('copy');}catch(_){}document.body.removeChild(t);done();}});"

pub fn main() {
  case build_site() {
    Ok(count) ->
      io.println(
        "Built Glui static site ("
        <> int.to_string(count)
        <> " HTML pages) into site/dist/",
      )
    Error(err) -> {
      io.println_error("SSG build failed: " <> err)
      panic as "SSG build failed"
    }
  }
}

fn build_site() -> Result(Int, String) {
  let _ = simplifile.delete(out_dir)

  use _ <- result.try(
    simplifile.copy_directory(static_dir, out_dir)
    |> result.map_error(fn(e) {
      "copy static dir failed: " <> simplifile.describe_error(e)
    }),
  )

  // Homepage routes (interactive Lustre application)
  use _ <- result.try(write_home_page(out_dir <> "/index.html", En))
  use _ <- result.try(ensure_dir(out_dir <> "/zh"))
  use _ <- result.try(write_home_page(out_dir <> "/zh/index.html", Zh))
  use _ <- result.try(write_home_page(out_dir <> "/404.html", En))

  // Docs index hub pages (/docs/ and /zh/docs/)
  use _ <- result.try(write_docs_index(En))
  use _ <- result.try(write_docs_index(Zh))

  // All 8 technical docs rendered directly to /docs/<slug>/ and /zh/docs/<slug>/
  let guides = docs_page.all_guides()
  use doc_pages_en <- result.try(build_docs_for_locale(guides, En))
  use doc_pages_zh <- result.try(build_docs_for_locale(guides, Zh))

  let robots = "User-agent: *\nAllow: /\n"
  use _ <- result.try(
    simplifile.write(out_dir <> "/robots.txt", robots)
    |> result.map_error(fn(e) {
      "write robots.txt failed: " <> simplifile.describe_error(e)
    }),
  )

  Ok(3 + 2 + doc_pages_en + doc_pages_zh)
}

fn ensure_dir(path: String) -> Result(Nil, String) {
  simplifile.create_directory_all(path)
  |> result.map_error(fn(e) {
    "mkdir " <> path <> " failed: " <> simplifile.describe_error(e)
  })
}

fn write_home_page(path: String, locale: Locale) -> Result(Nil, String) {
  let markup = home_document(locale) |> element.to_document_string
  simplifile.write(path, markup)
  |> result.map_error(fn(e) {
    "write " <> path <> " failed: " <> simplifile.describe_error(e)
  })
}

fn write_docs_index(locale: Locale) -> Result(Nil, String) {
  let dir = out_dir <> docs_page.docs_prefix(locale)
  use _ <- result.try(ensure_dir(dir))
  let title = case locale {
    En -> "Documentation — Glui"
    Zh -> "技术文档 — Glui"
  }
  let desc = case locale {
    En ->
      "Official Glui documentation: architecture, compile-time reactivity, components, effects & permissions, i18n, DevTools, Web WASM, and distribution."
    Zh ->
      "Glui 官方技术文档：架构概览、编译期响应式、组件库、权限安全、多语言、调试测试、Web WASM 与分发打包。"
  }
  let body = docs_page.index_view(locale)
  let markup =
    static_document(locale, title, desc, body)
    |> element.to_document_string
  simplifile.write(dir <> "/index.html", markup)
  |> result.map_error(fn(e) {
    "write " <> dir <> "/index.html failed: " <> simplifile.describe_error(e)
  })
}

fn build_docs_for_locale(
  guides: List(GuideMeta),
  locale: Locale,
) -> Result(Int, String) {
  build_guides_loop(guides, None, locale, 0)
}

fn build_guides_loop(
  remaining: List(GuideMeta),
  prev: Option(GuideMeta),
  locale: Locale,
  count: Int,
) -> Result(Int, String) {
  case remaining {
    [] -> Ok(count)
    [guide, ..rest] -> {
      let next = case rest {
        [n, ..] -> Some(n)
        [] -> None
      }
      use _ <- result.try(write_guide_page(guide, prev, next, locale))
      build_guides_loop(rest, Some(guide), locale, count + 1)
    }
  }
}

fn write_guide_page(
  guide: GuideMeta,
  prev: Option(GuideMeta),
  next: Option(GuideMeta),
  locale: Locale,
) -> Result(Nil, String) {
  let src_path = docs_source_dir <> "/" <> guide.file
  use raw_md <- result.try(
    simplifile.read(src_path)
    |> result.map_error(fn(e) {
      "read " <> src_path <> " failed: " <> simplifile.describe_error(e)
    }),
  )

  let prefix = docs_page.docs_prefix(locale)
  let parsed = markdown.parse(raw_md, prefix, repo_url)
  let body = docs_page.article_view(locale, guide, parsed, prev, next)

  let page_title = docs_page.guide_title(guide, locale) <> " — Glui Docs"
  let page_desc = docs_page.guide_summary(guide, locale)

  let dir = out_dir <> prefix <> "/" <> guide.slug
  use _ <- result.try(ensure_dir(dir))

  let markup =
    static_document(locale, page_title, page_desc, body)
    |> element.to_document_string

  simplifile.write(dir <> "/index.html", markup)
  |> result.map_error(fn(e) {
    "write " <> dir <> "/index.html failed: " <> simplifile.describe_error(e)
  })
}

fn shared_head_tags(title: String, description: String) -> List(Element(msg)) {
  [
    html.meta([charset("utf-8")]),
    html.meta([
      name("viewport"),
      content("width=device-width, initial-scale=1"),
    ]),
    html.meta([name("theme-color"), content("#FAF8F8")]),
    html.title([], title),
    html.meta([name("description"), content(description)]),
    html.meta([
      attribute("property", "og:type"),
      content("website"),
    ]),
    html.meta([
      attribute("property", "og:title"),
      content(title),
    ]),
    html.meta([
      attribute("property", "og:description"),
      content(description),
    ]),
    html.link([
      rel("icon"),
      type_("image/svg+xml"),
      href(favicon_href),
    ]),
    // Self-hosted Figtree + Intel One Mono
    html.link([rel("stylesheet"), href("/fonts/fonts.css")]),
    // Noto Sans SC subset fallback for Simplified Chinese typography
    html.link([
      rel("preconnect"),
      href("https://fonts.googleapis.com"),
    ]),
    html.link([
      rel("preconnect"),
      href("https://fonts.gstatic.com"),
      attribute("crossorigin", ""),
    ]),
    html.link([
      rel("stylesheet"),
      href(
        "https://fonts.googleapis.com/css2?family=Noto+Sans+SC:wght@400;500;600;700&display=swap",
      ),
    ]),
    // Compiled Tailwind CSS v4 + Fluent design system tokens
    html.link([rel("stylesheet"), href("/assets/glui_site.css")]),
  ]
}

fn home_document(locale: Locale) -> Element(model.Msg) {
  let c = i18n.get(locale)
  let locale_attr = case locale {
    En -> "en"
    Zh -> "zh"
  }
  let initial_body =
    model.initial(locale)
    |> view.page

  html.html(
    [
      attribute("lang", c.lang_code),
      attribute("data-locale", locale_attr),
    ],
    [
      html.head(
        [],
        list.append(shared_head_tags(c.meta_title, c.meta_description), [
          html.script([type_("module"), src("/assets/glui_site.js")], ""),
        ]),
      ),
      html.body([], [html.div([attribute.id("app")], [initial_body])]),
    ],
  )
}

fn static_document(
  locale: Locale,
  title: String,
  description: String,
  body_content: Element(Nil),
) -> Element(Nil) {
  let lang_code = case locale {
    En -> "en"
    Zh -> "zh-CN"
  }
  let locale_attr = case locale {
    En -> "en"
    Zh -> "zh"
  }

  html.html(
    [
      attribute("lang", lang_code),
      attribute("data-locale", locale_attr),
    ],
    [
      html.head([], shared_head_tags(title, description)),
      html.body([], [
        body_content,
        html.script([], docs_copy_script),
      ]),
    ],
  )
}
