#!/bin/sh
# With a version and verified source SHA-256, change the pin only after the
# current patch, native scenarios and reference outputs all agree.
set -eu
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
case $# in
    0) ;;
    2)
        case "$2" in *[!0-9a-f]*) exit 2 ;; esac
        [ "${#2}" = 64 ] || exit 2
        export GLEAM_UI_COMPILER_LOCK="$work/gleam.lock"
        printf '%s %s\n' "$1" "$2" > "$GLEAM_UI_COMPILER_LOCK" ;;
    *) echo 'usage: scripts/check-compiler.sh [VERSION SOURCE_SHA256]' >&2; exit 2 ;;
esac
./gleam-ui test --project examples
# A real grid trace exercises the inspector and the debugger's JSON budget.
vm="${CARGO_TARGET_DIR:-target}/debug/gleam-ui"
{
    printf 'click_id manual\ninput_at trace | '
    "$vm" build/grid.gui --inspect
    printf 'click_id parse\nsee 节点树\nsee 根节点\nclick_id more\n'
} > "$work/trace.smoke"
"$vm" build/devtools.gui --smoke "$work/trace.smoke"
for module in standard language; do
    (cd examples && gleam run --target erlang -m "$module") > "$work/reference"
    "$vm" "build/$module.gui" --smoke > "$work/native"
    case "$module" in
        standard) sed -n '/ — /p' "$work/native" | grep -v '^JSON:' > "$work/report" ;;
        language) sed '/^Mounted /d' "$work/native" > "$work/report" ;;
    esac
    diff -u "$work/reference" "$work/report"
    echo "Gleam/Erlang and native results agree: $module"
done
if [ $# = 2 ]; then cp "$GLEAM_UI_COMPILER_LOCK" compiler/gleam.lock; fi
