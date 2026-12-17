import gleam/io
import gleam/result
import lustre/attribute.{attribute, charset, content, href, name, rel, src, type_}
import lustre/element
import lustre/element/html
import simplifile

const out_dir = "dist"

const static_dir = "priv/static"

pub fn main() {
  case build_spa() {
    Ok(_) -> io.println("Built Glui SPA into site/dist/")
    Error(err) -> {
      io.println_error("SPA build failed: " <> err)
      panic as "SPA build failed"
    }
  }
}

fn build_spa() -> Result(Nil, String) {
  let _ = simplifile.delete(out_dir)

  use _ <- result.try(
    simplifile.copy_directory(static_dir, out_dir)
    |> result.map_error(fn(e) {
      "copy static dir failed: " <> simplifile.describe_error(e)
    }),
  )

  let html_doc = spa_shell() |> element.to_document_string
  use _ <- result.try(
    simplifile.write(out_dir <> "/index.html", html_doc)
    |> result.map_error(fn(e) {
      "write index.html failed: " <> simplifile.describe_error(e)
    }),
  )

  // Cloudflare Pages / Netlify SPA fallback for all non-file routes
  let redirects = "/* /index.html 200\n"
  use _ <- result.try(
    simplifile.write(out_dir <> "/_redirects", redirects)
    |> result.map_error(fn(e) {
      "write _redirects failed: " <> simplifile.describe_error(e)
    }),
  )

  let robots = "User-agent: *\nAllow: /\n"
  simplifile.write(out_dir <> "/robots.txt", robots)
  |> result.map_error(fn(e) {
    "write robots.txt failed: " <> simplifile.describe_error(e)
  })
}

fn spa_shell() {
  let title = "Glui — Native desktop apps in pure Gleam"
  let description =
    "Build native desktop applications in Gleam with Elm-style MVU, compile-time reactivity, compact bytecode, and a native Rust wgpu-gui runtime—no browser, JS engine, or BEAM required."

  html.html([attribute("lang", "en")], [
    html.head([], [
      html.meta([charset("utf-8")]),
      html.meta([
        name("viewport"),
        content("width=device-width, initial-scale=1"),
      ]),
      html.meta([name("theme-color"), content("#FAF8F8")]),
      html.title([], title),
      html.meta([name("description"), content(description)]),
      html.meta([attribute("property", "og:type"), content("website")]),
      html.meta([attribute("property", "og:title"), content(title)]),
      html.meta([
        attribute("property", "og:description"),
        content(description),
      ]),
      html.link([
        rel("icon"),
        type_("image/svg+xml"),
        href("/icons/glui.svg"),
      ]),
      // Self-hosted Figtree + Intel One Mono (zero external render-blocking fonts)
      html.link([rel("stylesheet"), href("/fonts/fonts.css")]),
      // Compiled Tailwind CSS v4 + Fluent Editorial Rose-Wine design tokens
      html.link([rel("stylesheet"), href("/assets/glui_site.css")]),
      html.script([type_("module"), src("/assets/glui_site.js")], ""),
    ]),
    html.body([], [html.div([attribute.id("app")], [])]),
  ])
}
