#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
GLUI_WEB_COMPILER="${GLUI_WEB_COMPILER:-1}" scripts/build-showcase.sh
cd web
npm ci --no-audit --no-fund
npm run build
