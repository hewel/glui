#!/bin/sh
set -eu
cd "$(dirname "$0")"
./build.sh
exec cargo run --locked --quiet -- build/counter.gui "$@"
