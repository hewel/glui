#!/bin/sh
set -eu
root=$(cd "$(dirname "$0")" && pwd)
project="$root/app"
entry=todos
run=false
mode=
usage() {
    echo 'usage: ./build.sh [--project DIR] [--entry MODULE] [--run] [--smoke | --dump]' >&2
    exit 2
}
while [ "$#" -gt 0 ]; do
    case "$1" in
        --project) [ "$#" -gt 1 ] || usage; project=$2; shift ;;
        --entry) [ "$#" -gt 1 ] || usage; entry=$2; shift ;;
        --run) run=true ;;
        --smoke|--dump) [ -z "$mode" ] || usage; run=true; mode=$1 ;;
        *) usage ;;
    esac
    shift
done
case "$entry" in ''|/*|*/|*//*|*[!a-z0-9_/]*) usage ;; esac
project=$(cd "$project" && pwd)
cd "$root"
version=1.19.2
checksum=d8796325dad02802dccc91568a90a00e43247cad1d87ddbd9779a99d3c435d61
archive=build/gleam-$version.tar.gz
fork=build/gleam-fork
mkdir -p build
work=$(mktemp -d "$root/build/gleam-app.XXXXXX")
stage=
trap 'rm -rf "$work" ${stage:+"$stage"}' EXIT

# The backend is linked, not copied. Cargo tracks its sources and the protocol crate.
sha256sum compiler/gleam.patch > "$work/stamp"
echo "$checksum" >> "$work/stamp"
if ! cmp -s "$work/stamp" "$fork/.vm-patch"; then
    if [ ! -f "$archive" ]; then
        curl -fLsS --retry 2 "https://codeload.github.com/gleam-lang/gleam/tar.gz/refs/tags/v$version" -o "$work/gleam.tar.gz"
        echo "$checksum  $work/gleam.tar.gz" | sha256sum -c - --quiet
        mv "$work/gleam.tar.gz" "$archive"
    else
        echo "$checksum  $archive" | sha256sum -c - --quiet
    fi
    mkdir "$work/fork"
    tar -xzf "$archive" --strip-components=1 -C "$work/fork"
    patch --quiet -p1 -F0 -t -N -d "$work/fork" < compiler/gleam.patch
    pass="$work/fork/compiler-core/src/build/project_compiler"
    mkdir -p "$pass"
    ln -s ../../../../../../compiler "$pass/native_ui"
    mv "$work/stamp" "$work/fork/.vm-patch"
    if [ -d "$fork" ]; then mv "$fork" "$work/old"; fi
    mv "$work/fork" "$fork"
fi
CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked --quiet -p gleam \
    --manifest-path "$fork/Cargo.toml" --target-dir build/gleam-target
compiler="$root/build/gleam-target/debug/gleam"

# A clean sibling preserves relative path dependencies and keeps every typed
# module available even when the user's ordinary Gleam build cache is warm.
stage=$(mktemp -d "$project/../.gleam-ui.XXXXXXXX")
cp -R "$project/src" "$project/gleam.toml" "$stage/"
if [ -f "$project/manifest.toml" ]; then cp "$project/manifest.toml" "$stage/"; fi
(cd "$stage" && GLEAM_VM_ENTRY="$entry" "$compiler" check)
out="build/$entry.gui"
mkdir -p "$(dirname "$out")"
mv "$stage/application.gui" "$out"
rm -rf "$work" "$stage"
trap - EXIT
if [ "$run" = true ]; then
    set -- "$out"
    if [ -n "$mode" ]; then set -- "$@" "$mode"; fi
    if [ "$mode" = --smoke ] && [ -f "$project/test/$entry.smoke" ]; then
        set -- "$@" "$project/test/$entry.smoke"
    fi
    exec cargo run --locked --quiet -- "$@"
else
    echo "$out"
fi
