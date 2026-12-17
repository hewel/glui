#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

# 1. Embed ../docs/*.md into src/glui_site/docs_data.gleam for instant SPA docs & search
gleam run --target erlang -m gen_docs

# 2. Compile Tailwind CSS v4 + minified Lustre SPA bundle into priv/static/assets/
gleam run --target erlang -m lustre/dev build --minify=true --no-html=true --outdir=priv/static/assets glui_site

# 3. Assemble SPA dist/ (index.html, _redirects, _headers, fonts, icons, assets)
gleam run --target erlang -m build_spa
