#!/bin/sh
set -eu
cd "$(dirname "$0")"
case "${1:-}" in
    --frontend|--entry|--gallery)
        if [ "$#" -lt 2 ]; then
            echo 'usage: ./run.sh [--frontend effect|solid|lui|react | --gallery effect|solid|lui|react | --entry FILE] [--smoke]' >&2
            exit 2
        fi
        bun ./build.mjs "$1" "$2"
        if [ "$1" = --gallery ]; then
            export IBEX_BLITZ_APP="build/gallery-$2.js"
            shift 2
            exec cargo run --locked --quiet --features gallery --example gallery -- "$@"
        elif [ "$1" = --frontend ]; then
            export IBEX_BLITZ_APP="build/counter-$2.js"
        else
            export IBEX_BLITZ_APP=build/entry.js
        fi
        shift 2
        ;;
    *) bun ./build.mjs ;;
esac
exec cargo run --locked --quiet -- "$@"
