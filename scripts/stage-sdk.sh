#!/bin/sh
# Stage only the files needed by the precompiled SDK; never ship build caches.
set -eu
[ "$#" = 6 ] || exit 2
out=$1
root=$2
runtime=$3
compiler=$4
platform=$5
suffix=$6
name=$("$runtime" --version)
case "$name" in 'glui '*) version=${name#glui } ;; *) echo 'Cannot identify SDK runtime version' >&2; exit 1 ;; esac
parent=$(dirname "$out")
mkdir -p "$parent"
mkdir "$out" || { echo "Choose a new SDK destination: $out" >&2; exit 1; }
trap 'rm -rf "$out"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
mkdir -p "$out/templates/starter/src" "$out/templates/starter/test"
install -m 755 "$runtime" "$out/glui$suffix"
install -m 755 "$compiler" "$out/gluic$suffix"
for package in glui glui_shadcn; do
    src="$root/packages/$package"
    mkdir -p "$out/packages/$package"
    cp -R "$src/src" "$src/gleam.toml" "$src/manifest.toml" "$out/packages/$package/"
done
cp "$root/templates/starter/src/main.gleam" "$out/templates/starter/src/"
cp "$root/templates/starter/test/main.smoke" "$out/templates/starter/test/"
cp "$root/LICENSE" "$out/LICENSE"
cp "$root/build/gleam-fork/LICENCE" "$out/GLEAM-LICENCE"
cp "$root/docs/distribution.md" "$out/README.md"
printf '%s %s\n' "$version" "$platform" > "$out/sdk-version"
trap - EXIT INT TERM
printf '%s\n' "$out"
