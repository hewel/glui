#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd -P)
caller=$PWD
usage() {
    echo 'usage: scripts/build.sh --compiler | --sdk DIRECTORY | --check [--project DIR] [--entry MODULE] | COMMAND [OPTIONS]' >&2
    exit 2
}
mode=${1:?missing command}
shift
profile=debug
case "$mode" in
    --compiler) [ "$#" = 0 ] || usage ;;
    --sdk) [ "$#" = 1 ] || usage; profile=release ;;
    run|dev|preview|bench|package) profile=release ;;
    --check|build|test|dump|inspect|snapshot|diagnostics|toolchain|hex-tarball|i18n) ;;
    *) usage ;;
esac

# Leave SDK argument parsing to Rust. Only inspect checkout-specific defaults.
project=
entry=
checkout_options() {
    while [ "$#" -gt 0 ]; do
        case "$1" in
            --project) project=${2:?missing project}; shift ;;
            --entry) entry=${2:?missing module}; shift ;;
            --release) profile=release ;;
            *) [ "$mode" != --check ] || usage
               case "$1" in --format|--output|--sign) [ "$#" -gt 1 ] || usage; shift ;; esac ;;
        esac
        shift
    done
}
case "$mode" in
    --compiler|--sdk|toolchain|hex-tarball|i18n) ;;
    *)
        checkout_options "$@"
        if [ -z "$project" ]; then
            project=$caller
            if [ ! -f gleam.toml ]; then
                project="$root/examples"
                set -- "$@" --project "$project"
            fi
        fi
        project=$(CDPATH= cd -- "$project" && pwd -P)
        if [ "$project" = "$root/examples" ]; then
            export GLUI_BUILD_OUTPUT="$root/build"
            # An explicit entry would disable SDK scenario discovery.
            if [ -z "$entry" ] && [ "$mode" != test ]; then
                entry=todos
                set -- "$@" --entry "$entry"
            fi
        fi ;;
esac
cd "$root"
case $(uname -s) in
    Darwin) host_os=macos; suffix= ;;
    MINGW*|MSYS*|CYGWIN*) host_os=windows; suffix=.exe ;;
    Linux) host_os=linux; suffix= ;;
    *) echo 'Unsupported native host' >&2; exit 2 ;;
esac
case $(uname -m) in
    arm64|aarch64) host_arch=aarch64 ;;
    x86_64|amd64) host_arch=x86_64 ;;
    i?86) host_arch=x86 ;;
    *) host_arch=$(uname -m) ;;
esac
mkdir -p build
work=$(mktemp -d "$root/build/glui-app.XXXXXX")
cleanup() {
    rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
compiler_profile=debug
if [ "$mode" = --sdk ]; then compiler_profile=release; fi
if [ "$mode" = toolchain ] || [ "$mode" = i18n ]; then
    compiler=
elif [ -n "${GLUI_COMPILER:-}" ] && [ "$mode" != --sdk ]; then
    compiler=$GLUI_COMPILER
    case "$compiler" in /*|[A-Za-z]:*) ;; *) compiler="$caller/$compiler" ;; esac
    [ -x "$compiler" ] || { echo "Missing executable compiler: $compiler" >&2; exit 1; }
else
    build_compiler() {
        set -- build --locked --quiet -p gleam --manifest-path build/gleam-fork/Cargo.toml --target-dir build/gleam-target
        if [ "$compiler_profile" = release ]; then set -- "$@" --release; fi
        CARGO_PROFILE_DEV_DEBUG=0 scripts/prepare-gleam.sh cargo "$@"
    }
    build_compiler
    compiler="$root/build/gleam-target/$compiler_profile/gleam$suffix"
fi
if [ "$mode" = --compiler ]; then printf '%s\n' "$compiler"; exit 0; fi

if [ "$mode" = --check ]; then
    entry=${entry:-main}
    printf '%s\n' "$entry" | LC_ALL=C grep -Eq '^[a-z][a-z0-9_]*(/[a-z][a-z0-9_]*)*$' || usage
    stage="$work/stage"
    mkdir -p "$stage/build/packages"
    base=$project
    if [ "$host_os" = windows ]; then
        cp -R "$project/src" "$stage/"
        if command -v cygpath >/dev/null 2>&1; then base=$(cygpath -m "$project"); fi
    else
        ln -s "$project/src" "$stage/src"
    fi
    # Gleam writes local paths both inline and in dependency tables. Keep
    # absolute Unix, drive and UNC paths, and preserve TOML string escaping.
    rebase() {
        BASE="$base" awk '
            BEGIN {
                base = ENVIRON["BASE"]
                for (i = 1; i <= length(base); i++) {
                    c = substr(base, i, 1)
                    prefix = prefix (c == "\"" || c == "\\" ? "\\" : "") c
                }
            }
            {
                line = $0
                while (match(line, /(^|[[:space:]{,.])path[[:space:]]*=[[:space:]]*"/)) {
                    printf "%s", substr(line, 1, RSTART + RLENGTH - 1)
                    line = substr(line, RSTART + RLENGTH)
                    if (line !~ /^(\/|[A-Za-z]:[\/\\]|\\\\)/) printf "%s/", prefix
                }
                print line
            }
        ' "$1"
    }
    rebase "$project/gleam.toml" > "$stage/gleam.toml"
    if [ -f "$project/manifest.toml" ]; then
        rebase "$project/manifest.toml" > "$stage/manifest.toml"
    fi
    for file in "$project"/build/packages/*.config_fingerprint; do
        if [ -f "$file" ] && [ ! -L "$file" ]; then cp -p "$file" "$stage/build/packages/"; fi
    done
    unset GLUI_DEV
    (cd "$stage" && GLUI_ENTRY="$entry" GLUI_PRIV_DIR="$base/priv" "$compiler" check)
    exit 0
fi

build_runtime() {
    set -- build --locked --quiet --bin glui
    if [ "${GLUI_GPU:-1}" = 0 ]; then set -- "$@" --no-default-features; fi
    if [ "$profile" = release ]; then set -- "$@" --release; fi
    cargo "$@"
}
build_runtime
runtime="${CARGO_TARGET_DIR:-$root/target}/$profile/glui$suffix"
case "$runtime" in /*|[A-Za-z]:*) ;; *) runtime="$root/$runtime" ;; esac
cleanup
trap - EXIT INT TERM
cd "$caller"
if [ "$mode" = --sdk ]; then
    exec sh "$root/scripts/stage-sdk.sh" "$1" "$root" "$runtime" "$compiler" "$host_os-$host_arch" "$suffix"
fi
export GLUI_REPO="$root" GLUI_COMPILER="$compiler"
exec "$runtime" --sdk "$mode" "$@"
