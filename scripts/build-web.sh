#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
scripts/build-showcase.sh
cd web
npm ci --no-audit --no-fund
npm run build
