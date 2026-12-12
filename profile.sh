#!/bin/sh
set -eu
cd "$(dirname "$0")"
if [ "${1:-}" = frontends ]; then
    shift
    bun ./build.mjs --frontends
    if [ "$#" -gt 0 ]; then
        export BLITZ_FRONTEND="$1"
        shift
        exec cargo run --release --locked --features frontends --example dashboard -- --scenario "$@"
    fi
    cargo test --release --locked --features frontends --lib runtime::profile::dashboard_frontends \
        -- --ignored --exact --test-threads=1
    exec bun ./profile/frontends.mjs
fi
bun ./build.mjs --profile
if [ "$#" -gt 0 ]; then
    case "$1" in
        phases)
            cargo test --release --locked --features gui-bench --lib runtime::profile::dashboard_phases \
                -- --ignored --exact --test-threads=1
            exec bun ./profile/phases.mjs
            ;;
        memory)
            if [ "$#" -eq 1 ]; then
                set -- memory --rows 300
            fi
            if [ "$#" -ne 3 ] || [ "$2" != --rows ] || [ "$(uname -s)" != Linux ]; then
                echo "Usage (Linux): ./profile.sh memory [--rows N]" >&2
                exit 2
            fi
            BLITZ_MEMORY_ROWS=$3 cargo test --release --locked --features gui-bench \
                --lib window::renderer::memory::startup -- --ignored --exact --nocapture --test-threads=1
            cat build/memory.csv
            exit
            ;;
        app|list) set -- --scenario "$@" ;;
    esac
    exec cargo run --release --locked --features gui-bench --example dashboard -- "$@"
fi
cargo test --release --locked --features gui-bench --lib runtime::profile::paired_turns -- --ignored --exact --test-threads=1
bun ./profile/report.mjs
