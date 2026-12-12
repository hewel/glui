#!/bin/sh
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
project="$root/app"
entry=
run=false
mode=
profile=debug
format=
selected=
snapshot=
sign=
sdk_dir=
usage() {
    echo 'usage: ./build.sh [--project DIR] [--entry MODULE] [--release] [--run | --smoke | --dump | --dev | --check | --inspect | --snapshot FILE | --bench | --diagnostics | --package [--format FORMAT] [--output PATH] [--sign IDENTITY]]
       ./build.sh --sdk DIRECTORY
       ./build.sh --compiler | --sdk-command COMMAND [ARG ...]' >&2
    exit 2
}
set_mode() { [ -z "$mode" ] || usage; mode=$1; }
while [ "$#" -gt 0 ]; do
    case "$1" in
        --project) [ "$#" -gt 1 ] || usage; project=$2; shift ;;
        --entry) [ "$#" -gt 1 ] || usage; entry=$2; shift ;;
        --release) profile=release ;;
        --run) run=true ;;
        --smoke|--dump|--dev|--check|--inspect|--bench|--diagnostics|--package|--compiler) set_mode "$1" ;;
        --snapshot) [ "$#" -gt 1 ] || usage; set_mode "$1"; snapshot=$2; shift ;;
        --sdk) [ "$#" -gt 1 ] || usage; set_mode "$1"; sdk_dir=$2; profile=release; shift ;;
        --sdk-command) set_mode "$1"; shift; [ "$#" -gt 0 ] || usage; break ;;
        --format) [ "$#" -gt 1 ] || usage; format=$2; shift ;;
        --output) [ "$#" -gt 1 ] || usage; selected=$2; shift ;;
        --sign) [ "$#" -gt 1 ] || usage; sign=$2; shift ;;
        *) usage ;;
    esac
    shift
done
# Hot reload and inspection are runtime modes, not Rust debug builds.
if [ "$run" = true ]; then profile=release; fi
case "$mode" in --dev|--bench|--package) profile=release ;; esac
caller=$PWD
case "$snapshot" in ''|/*|[A-Za-z]:*) ;; *) snapshot="$caller/$snapshot" ;; esac
case "$selected" in ''|/*|[A-Za-z]:*) ;; *) selected="$caller/$selected" ;; esac
case "$sdk_dir" in ''|/*|[A-Za-z]:*) ;; *) sdk_dir="$caller/$sdk_dir" ;; esac
if [ "$mode" != --package ]; then [ -z "$format$selected$sign" ] || usage; fi
if [ "$mode" != --compiler ] && [ "$mode" != --sdk ] && [ "$mode" != --sdk-command ]; then
    project=$(CDPATH= cd -- "$project" && pwd -P)
    if [ "$project" = "$root/app" ]; then
        entry=${entry:-todos}
        output="$root/build"
    else
        entry=${entry:-main}
        output="$project/build/native"
    fi
    case "$entry" in /*|*/|*//*|*[!a-z0-9_/]*) usage ;; esac
fi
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
stage=
lockdir=
cleanup() {
    [ -z "$lockdir" ] || rmdir "$lockdir"
    rm -rf "$work" ${stage:+"$stage"}
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
compiler_profile=debug
if [ "$mode" = --sdk ]; then compiler_profile=release; fi
if [ "$mode" = --sdk-command ] && [ "$1" = toolchain ]; then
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
if [ "$mode" != --check ] && { [ "$run" = true ] || [ -n "$mode" ] || [ "$profile" = release ]; }; then
    build_runtime() {
        set -- build --locked --quiet --bin gleam-vm
        if [ "${GLEAM_UI_GPU:-1}" = 0 ]; then set -- "$@" --no-default-features; fi
        if [ "$profile" = release ]; then set -- "$@" --release; fi
        cargo "$@"
    }
    build_runtime
    vm="${CARGO_TARGET_DIR:-$root/target}/$profile/gleam-vm$suffix"
    case "$vm" in /*|[A-Za-z]:*) ;; *) vm="$root/$vm" ;; esac
fi
if [ "$mode" = --sdk ]; then
    sh "$root/support/stage-sdk.sh" "$sdk_dir" "$root" "$vm" "$compiler" "$host_os-$host_arch" "$suffix"
    exit 0
fi
if [ "$mode" = --sdk-command ]; then
    cd "$caller"
    GLEAM_UI_REPO="$root" GLEAM_UI_COMPILER="$compiler" "$vm" --sdk "$@"
    exit 0
fi
if [ "$mode" = --package ]; then
    set -- --sdk package --project "$project" --entry "$entry"
    if [ -n "$format" ]; then set -- "$@" --format "$format"; fi
    if [ -n "$selected" ]; then set -- "$@" --output "$selected"; fi
    if [ -n "$sign" ]; then set -- "$@" --sign "$sign"; fi
    cd "$caller"
    GLEAM_UI_REPO="$root" GLEAM_UI_COMPILER="$compiler" GLEAM_UI_BUILD_OUTPUT="$output" "$vm" "$@"
    exit 0
fi
if [ "$mode" = --dev ]; then
    cleanup
    trap - EXIT INT TERM
    exec "$vm" --dev "$compiler" "$project" "$entry"
fi

# A clean sibling preserves relative path dependencies and forces Gleam to
# return typed bodies, not interfaces alone from the project's normal cache.
stage=$(mktemp -d "$project/../.gleam-ui.XXXXXXXX")
for folder in "$project"/*; do
    [ -d "$folder" ] || continue
    case "${folder##*/}" in build|test|priv) continue ;; esac
    if [ "$host_os" = windows ]; then
        cp -R "$folder" "$stage/"
    else
        ln -s "$folder" "$stage/"
    fi
done
cp "$project/gleam.toml" "$stage/"
if [ -f "$project/manifest.toml" ]; then
    cp "$project/manifest.toml" "$stage/"
    # Without local package fingerprints Gleam resolves every locked Hex
    # dependency online, even for a fully cached, unchanged project.
    mkdir -p "$stage/build/packages"
    for fingerprint in "$project"/build/packages/*.config_fingerprint; do
        if [ -f "$fingerprint" ] && [ ! -L "$fingerprint" ]; then
            cp -p "$fingerprint" "$stage/build/packages/"
        fi
    done
fi
if [ "$mode" = --diagnostics ]; then export GLEAM_UI_DIAGNOSTICS=1; fi
(cd "$stage" && GLEAM_VM_ENTRY="$entry" GLEAM_UI_PRIV_DIR="$project/priv" "$compiler" check)
if [ "$mode" = --check ]; then exit 0; fi
out="$output/$entry.gui"
mkdir -p "$(dirname "$out")"
mv "$stage/application.gui" "$out"
cleanup
trap - EXIT INT TERM
if [ "$mode" = --smoke ] && [ -f "$project/test/$entry.smoke" ]; then
    exec "$vm" "$out" --smoke "$project/test/$entry.smoke"
elif [ "$mode" = --snapshot ]; then
    exec "$vm" "$out" --snapshot "$snapshot"
elif [ -n "$mode" ]; then
    exec "$vm" "$out" "$mode"
elif [ "$run" = true ]; then
    exec "$vm" "$out"
else
    printf '%s\n' "$out"
fi
