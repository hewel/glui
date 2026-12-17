#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"

# 1. Compile Tailwind CSS v4 + minified Lustre client bundle into priv/static/assets/
gleam run --target erlang -m lustre/dev build --minify=true --no-html=true --outdir=priv/static/assets glui_site

# 2. Generate static HTML routes (/ and /zh/) + copy static assets into dist/
gleam run --target erlang -m build_ssg
