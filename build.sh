#!/bin/sh
set -eu
cd "$(dirname "$0")"
root=$PWD
version=1.19.2
checksum=d8796325dad02802dccc91568a90a00e43247cad1d87ddbd9779a99d3c435d61
archive=build/gleam-$version.tar.gz
fork=build/gleam-fork
mkdir -p build
work=$(mktemp -d "$root/build/gleam-app.XXXXXX")
trap 'rm -rf "$work"' EXIT

# Keep the host and compiler on exactly the same instruction and template definitions.
sha256sum compiler/gleam.patch compiler/*.rs src/bytecode.rs src/template.rs > "$work/stamp"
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
    pass="$work/fork/compiler-core/src/build/package_compiler/native_ui"
    mkdir "$pass"
    cp compiler/native_ui.rs "$pass.rs"
    cp compiler/lower.rs src/bytecode.rs src/template.rs "$pass/"
    mv "$work/stamp" "$work/fork/.vm-patch"
    if [ -d "$fork" ]; then mv "$fork" "$work/old"; fi
    mv "$work/fork" "$fork"
fi
CARGO_PROFILE_DEV_DEBUG=0 cargo build --locked --quiet -p gleam \
    --manifest-path "$fork/Cargo.toml" --target-dir build/gleam-target
compiler="$root/build/gleam-target/debug/gleam"

# Gleam doesn't include external lowering options in its module cache key.
cp -R app/src app/gleam.toml app/manifest.toml "$work/"
cd "$work"
GLEAM_VM_ENTRY=counter "$compiler" check
mv counter.gui "$root/build/counter.gui"
