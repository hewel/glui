#!/bin/sh
set -eu
root=$(cd "$(dirname "$0")" && pwd)
project="$root/app"
entry=
run=false
mode=
profile=debug
usage() {
    echo 'usage: ./build.sh [--project DIR] [--entry MODULE] [--release] [--run | --smoke | --dump | --dev | --check | --package]' >&2
    exit 2
}
while [ "$#" -gt 0 ]; do
    case "$1" in
        --project) [ "$#" -gt 1 ] || usage; project=$2; shift ;;
        --entry) [ "$#" -gt 1 ] || usage; entry=$2; shift ;;
        --run) run=true ;;
        --release) profile=release ;;
        --smoke|--dump|--dev|--package|--check) [ -z "$mode" ] || usage; run=true; mode=$1 ;;
        *) usage ;;
    esac
    shift
done
project=$(cd "$project" && pwd)
if [ "$project" = "$root/app" ]; then
    entry=${entry:-todos}
    output="$root/build"
else
    entry=${entry:-main}
    output="$project/build/native"
fi
case "$entry" in /*|*/|*//*|*[!a-z0-9_/]*) usage ;; esac
cd "$root"
read -r version checksum < "${GLEAM_UI_COMPILER_LOCK:-compiler/gleam.lock}"
case "$version" in ''|*[!0-9.]*) echo 'Invalid Gleam release version' >&2; exit 2 ;; esac
archive=build/gleam-$version.tar.gz
fork=build/gleam-fork
mkdir -p build
work=$(mktemp -d "$root/build/gleam-app.XXXXXX")
stage=
trap 'rm -rf "$work" ${stage:+"$stage"}' EXIT

# Keep a parallel build from swapping out the fork while Cargo is reading it.
exec 9>build/gleam-build.lock
flock 9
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
exec 9>&-
if [ "$run" = true ] && [ "$mode" != --check ] || [ "$profile" = release ]; then
    set -- build --locked --quiet --bin gleam-vm
    if [ "$profile" = release ]; then set -- "$@" --release; fi
    cargo "$@"
    vm="${CARGO_TARGET_DIR:-$root/target}/$profile/gleam-vm"
fi
if [ "$mode" = --dev ]; then
    rm -rf "$work"
    trap - EXIT
    exec "$vm" --dev "$compiler" "$project" "$entry"
fi

# A clean sibling preserves relative path dependencies and keeps every typed
# module available even when the user's ordinary Gleam build cache is warm.
stage=$(mktemp -d "$project/../.gleam-ui.XXXXXXXX")
# Keep local path packages such as vendor/ui reachable, but never reuse or
# write through to the project's caches, or include test modules in the app.
for folder in "$project"/*; do
    [ -d "$folder" ] || continue
    case "${folder##*/}" in build|test) continue ;; esac
    ln -s "$folder" "$stage/"
done
cp "$project/gleam.toml" "$stage/"
if [ -f "$project/manifest.toml" ]; then cp "$project/manifest.toml" "$stage/"; fi
(cd "$stage" && GLEAM_VM_ENTRY="$entry" "$compiler" check)
if [ "$mode" = --check ]; then exit 0; fi
out="$output/$entry.gui"
mkdir -p "$(dirname "$out")"
mv "$stage/application.gui" "$out"
rm -rf "$work" "$stage"
trap - EXIT
if [ "$mode" = --package ]; then
    destination="$output/dist/$entry"
    mkdir -p "$(dirname "$destination")"
    cp "$out" "$destination.gui"
    install -m 755 "$vm" "$destination"
    echo "$destination"
elif [ "$run" = true ]; then
    set -- "$out"
    if [ -n "$mode" ]; then set -- "$@" "$mode"; fi
    if [ "$mode" = --smoke ] && [ -f "$project/test/$entry.smoke" ]; then
        set -- "$@" "$project/test/$entry.smoke"
    fi
    exec "$vm" "$@"
else
    echo "$out"
fi
