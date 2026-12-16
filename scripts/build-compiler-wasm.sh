#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
case "$#:$*" in
    0:|1:--bundle) ;;
    *) echo 'usage: scripts/build-compiler-wasm.sh [--bundle]' >&2; exit 2 ;;
esac
out="$PWD/build/glui-compiler-wasm"
# wasm-pack selects the wasm-bindgen CLI matching the fork's Cargo.lock.
stack='-C link-arg=-zstack-size=8388608'
case " ${RUSTFLAGS:-} " in
    *" $stack "*) ;;
    *) export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }$stack" ;;
esac
scripts/prepare-gleam.sh wasm-pack build build/gleam-fork/compiler-wasm \
    --target web --release --no-opt --out-name glui_compiler_wasm --out-dir "$out" \
    -- --locked --features glui

if [ "${1:-}" = --bundle ]; then
    python3 - "$out/dependencies.json" <<'PY'
import json, sys, tomllib
from pathlib import Path

def package(root):
    config = tomllib.loads((root / 'gleam.toml').read_text(encoding='utf-8'))
    files = {path.relative_to(root).as_posix(): path.read_text(encoding='utf-8')
             for path in sorted((root / 'src').rglob('*.gleam'))}
    return {'config': config, 'files': files}

stdlib = Path('examples/build/packages/gleam_stdlib')
if not (stdlib / 'gleam.toml').is_file():
    sys.exit('Fetch dependencies first: (cd examples && gleam deps download)')
deps = [package(stdlib)]
for root in (Path('packages/glui'), Path('packages/glui_shadcn')):
    dep = package(root)
    if deps[0]['config']['version'] != dep['config']['dependencies']['gleam_stdlib']:
        sys.exit(f'Installed gleam_stdlib does not match {root}/gleam.toml')
    deps.append(dep)
Path(sys.argv[1]).write_text(json.dumps(deps, ensure_ascii=False, separators=(',', ':')), encoding='utf-8')
PY
fi
