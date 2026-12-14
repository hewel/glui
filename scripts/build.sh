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
    --check|build|test|dump|inspect|snapshot|diagnostics|toolchain|hex-tarball) ;;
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
    --compiler|--sdk|toolchain|hex-tarball) ;;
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
            export GLEAM_UI_BUILD_OUTPUT="$root/build"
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
sha256() {
    if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1"; else shasum -a 256 "$1"; fi
}
verify_archive() {
    actual=$(sha256 "$1")
    [ "${actual%% *}" = "$checksum" ] || { echo "Gleam archive SHA-256 mismatch: $1" >&2; exit 1; }
}
mkdir -p build
work=$(mktemp -d "$root/build/gleam-app.XXXXXX")
lockdir=
cleanup() {
    [ -z "$lockdir" ] || rmdir "$lockdir"
    rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
compiler_profile=debug
if [ "$mode" = --sdk ]; then compiler_profile=release; fi
if [ "$mode" = toolchain ]; then
    compiler=
elif [ -n "${GLEAM_UI_COMPILER:-}" ] && [ "$mode" != --sdk ]; then
    compiler=$GLEAM_UI_COMPILER
    case "$compiler" in /*|[A-Za-z]:*) ;; *) compiler="$caller/$compiler" ;; esac
    [ -x "$compiler" ] || { echo "Missing executable compiler: $compiler" >&2; exit 1; }
else
    read -r version checksum < "${GLEAM_UI_COMPILER_LOCK:-compiler/gleam.lock}"
    case "$version" in ''|*[!0-9.]*) echo 'Invalid Gleam release version' >&2; exit 2 ;; esac
    case "$checksum" in *[!0-9a-f]*) usage ;; esac
    [ "${#checksum}" = 64 ] || usage
    archive=build/gleam-$version.tar.gz
    fork=build/gleam-fork
    # The lock covers both changing the source tree and compiling it.
    if command -v flock >/dev/null 2>&1; then
        exec 9>build/gleam-build.lock
        flock 9
    elif mkdir build/gleam-build.guard 2>/dev/null; then
        lockdir=build/gleam-build.guard
    else
        echo 'Another compiler setup is using build/gleam-build.guard. If it was interrupted, remove the empty guard directory and retry.' >&2
        exit 1
    fi
    sha256 compiler/gleam.patch > "$work/stamp"
    printf '%s\n' "$checksum" >> "$work/stamp"
    if ! cmp -s "$work/stamp" "$fork/.vm-patch"; then
        if [ ! -f "$archive" ]; then
            curl -fLsS --retry 2 "https://codeload.github.com/gleam-lang/gleam/tar.gz/refs/tags/v$version" -o "$work/gleam.tar.gz"
            verify_archive "$work/gleam.tar.gz"
            mv "$work/gleam.tar.gz" "$archive"
        else
            verify_archive "$archive"
        fi
        mkdir "$work/fork"
        tar -xzf "$archive" --strip-components=1 -C "$work/fork"
        patch --quiet -p1 -F0 -t -N -d "$work/fork" < compiler/gleam.patch
        pass="$work/fork/compiler-core/src/build/project_compiler"
        mkdir -p "$pass"
        if [ "$host_os" != windows ]; then ln -s ../../../../../../compiler "$pass/native_ui"; fi
        mv "$work/stamp" "$work/fork/.vm-patch"
        if [ -d "$fork" ]; then mv "$fork" "$work/old"; fi
        mv "$work/fork" "$fork"
    fi
    if [ "$host_os" = windows ]; then
        # Git Bash does not create real symlinks on a default Windows account.
        pass="$fork/compiler-core/src/build/project_compiler/native_ui"
        rm -rf "$pass"
        mkdir -p "$pass"
        cp -R compiler/. "$pass/"
    fi
    build_compiler() {
        set -- build --locked --quiet -p gleam --manifest-path "$fork/Cargo.toml" --target-dir build/gleam-target
        if [ "$compiler_profile" = release ]; then set -- "$@" --release; fi
        CARGO_PROFILE_DEV_DEBUG=0 cargo "$@"
    }
    build_compiler
    compiler="$root/build/gleam-target/$compiler_profile/gleam$suffix"
    if [ -n "$lockdir" ]; then rmdir "$lockdir"; lockdir=; else exec 9>&-; fi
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
    unset GLEAM_UI_DEV
    (cd "$stage" && GLEAM_UI_ENTRY="$entry" GLEAM_UI_PRIV_DIR="$base/priv" "$compiler" check)
    exit 0
fi

build_runtime() {
    set -- build --locked --quiet --bin gleam-ui
    if [ "${GLEAM_UI_GPU:-1}" = 0 ]; then set -- "$@" --no-default-features; fi
    if [ "$profile" = release ]; then set -- "$@" --release; fi
    cargo "$@"
}
build_runtime
runtime="${CARGO_TARGET_DIR:-$root/target}/$profile/gleam-ui$suffix"
case "$runtime" in /*|[A-Za-z]:*) ;; *) runtime="$root/$runtime" ;; esac
cleanup
trap - EXIT INT TERM
cd "$caller"
if [ "$mode" = --sdk ]; then
    exec sh "$root/scripts/stage-sdk.sh" "$1" "$root" "$runtime" "$compiler" "$host_os-$host_arch" "$suffix"
fi
export GLEAM_UI_REPO="$root" GLEAM_UI_COMPILER="$compiler"
exec "$runtime" --sdk "$mode" "$@"
