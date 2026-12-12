#!/bin/sh
set -eu
cd "$(dirname "$0")"
bun ./build.mjs --profile
if [ "$#" -gt 0 ]; then
    exec cargo run --release --locked --features gui-bench --example dashboard -- "$@"
fi
cargo test --release --locked --features gui-bench --lib runtime::profile::paired_turns -- --ignored --exact --test-threads=1
bun ./profile/report.mjs
