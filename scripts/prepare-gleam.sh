#!/bin/sh
# Prepare the pinned fork and optionally run a build while still holding its lock.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd -P)
cd "$root"
read -r version checksum < "${GLUI_COMPILER_LOCK:-compiler/gleam.lock}"
case "$version" in ''|*[!0-9.]*) echo 'Invalid Gleam release version' >&2; exit 2 ;; esac
case "$checksum" in *[!0-9a-f]*) echo 'Invalid Gleam checksum' >&2; exit 2 ;; esac
[ "${#checksum}" = 64 ] || { echo 'Invalid Gleam checksum' >&2; exit 2; }
archive=build/gleam-$version.tar.gz
fork=build/gleam-fork
sha256() {
    if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1"; else shasum -a 256 "$1"; fi
}
verify_archive() {
    actual=$(sha256 "$1")
    [ "${actual%% *}" = "$checksum" ] || { echo "Gleam archive SHA-256 mismatch: $1" >&2; exit 1; }
}
mkdir -p build
work=$(mktemp -d "$root/build/gleam-setup.XXXXXX")
lockdir=
cleanup() {
    [ -z "$lockdir" ] || rmdir "$lockdir"
    rm -rf "$work"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
if command -v flock >/dev/null 2>&1; then
    exec 9>build/gleam-build.lock
    flock 9
elif mkdir build/gleam-build.guard 2>/dev/null; then
    lockdir=build/gleam-build.guard
else
    echo 'Another compiler setup is using build/gleam-build.guard. If it was interrupted, remove the empty guard directory and retry.' >&2
    exit 1
fi
case $(uname -s) in
    MINGW*|MSYS*|CYGWIN*) windows=yes ;;
    *) windows=no ;;
esac
core=compiler-core/src/build/project_compiler/glui
wasm=compiler-wasm/src/glui
sha256 compiler/gleam.patch > "$work/stamp"
printf '%s\n' "$checksum" >> "$work/stamp"
if ! cmp -s "$work/stamp" "$fork/.glui-patch"; then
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
    mkdir -p "$work/fork/${core%/*}"
    if [ "$windows" = no ]; then
        ln -s ../../../../../../compiler "$work/fork/$core"
        ln -s ../../../../compiler/wasm "$work/fork/$wasm"
    fi
    mv "$work/stamp" "$work/fork/.glui-patch"
    if [ -d "$fork" ]; then mv "$fork" "$work/old"; fi
    mv "$work/fork" "$fork"
fi
if [ "$windows" = yes ]; then
    # Git Bash does not create real symlinks on a default Windows account.
    rm -rf "$fork/$core" "$fork/$wasm"
    cp -R compiler "$fork/$core"
    cp -R compiler/wasm "$fork/$wasm"
fi
if [ "$#" -gt 0 ]; then "$@"; fi
