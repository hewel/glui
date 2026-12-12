#!/bin/sh
set -eu
cd "$(dirname "$0")"
bun ./build.mjs
exec cargo run --locked --quiet -- "$@"
