#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p build
work=$(mktemp -d "$PWD/build/showcase.XXXXXX")
trap 'rm -rf "$work"' EXIT

# Let wasm-pack select the CLI matching Cargo.lock. Avoid an additional,
# unpinned Binaryen download (Rust still builds with release optimizations).
wasm-pack build crates/runtime-web --target web --release --no-opt \
    --out-dir "$work/pkg" -- --locked

./glui new "$work/starter" >/dev/null
compiler=$(scripts/build.sh --compiler)
export GLUI_COMPILER="$compiler" GLUI_REPO="$PWD" GLUI_BUILD_OUTPUT="$work/native"
# Bootstrap the checkout SDK once, then reuse the same binary and its clean
# project staging for every entry, without rebuilding Cargo targets per row.
GLUI_GPU=0 ./glui build --project "$work/starter" --entry main
python3 web/showcase.py "$work" "${CARGO_TARGET_DIR:-target}/debug/glui"
rm -rf web/generated
mv "$work/generated" web/generated
