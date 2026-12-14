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
        export GLUI_COMPILER_LOCK="$work/gleam.lock"
        printf '%s %s\n' "$1" "$2" > "$GLUI_COMPILER_LOCK" ;;
    *) echo 'usage: scripts/check-compiler.sh [VERSION SOURCE_SHA256]' >&2; exit 2 ;;
esac
./glui test --project examples
vm="${CARGO_TARGET_DIR:-target}/debug/glui"
if [ -z "${GLUI_COMPILER:-}" ]; then
    CARGO_PROFILE_DEV_DEBUG=0 cargo test --locked --quiet -p gleam-core --lib \
        --manifest-path build/gleam-fork/Cargo.toml --target-dir build/gleam-target glui::
fi
compiler=$(scripts/build.sh --compiler)
# Compile the same tree with and without lexical scope. Check the lowering
# path explicitly so a regression to two fragments cannot pass this test.
mkdir -p "$work/packages/glui"
cp -R packages/glui/src packages/glui/gleam.toml "$work/packages/glui/"
for mode in template fragment incremental; do
    project="$work/$mode"
    mkdir -p "$project/src"
    cp examples/gleam.toml examples/manifest.toml "$project/"
    awk -v mode="$mode" 'BEGIN {
        print "import glui\nimport glui/style"
        print "pub fn init() { 0 }\npub fn update(m, _) { m }"
        print "pub fn view(_) {"
        leaf = "glui.Text(\"deep leaf\")"
        if (mode != "template") { print "let leaf = " leaf; leaf = "leaf" }
        for (i = 0; i < 48; i++) leaf = "glui.Styled(glui.Column([" leaf "]), [style.Gap(2)])"
        for (; i < 127; i++) leaf = "glui.Column([" leaf "])"
        print leaf "\n}"
    }' > "$project/src/main.gleam"
    if [ "$mode" = incremental ]; then
        (cd "$project" && printf '\n' | GLUI_DEV=1 GLUI_ENTRY=main "$compiler" check) > "$work/dev"
        [ "$(grep -c '^@glui:ready' "$work/dev")" = 2 ]
        cmp "$work/fragment/application.glui" "$project/application.glui"
        continue
    fi
    (cd "$project" && GLUI_ENTRY=main "$compiler" check)
    pkg="$project/application.glui"
    "$vm" "$pkg" --dump > "$project/dump"
    "$vm" "$pkg" --smoke > "$project/text"
    "$vm" "$pkg" --inspect > "$project/inspect"
    # Ignore compiler locations and timings, not bounds, styles or parents.
    jq -S '[.nodes[] | del(.source)]' "$project/inspect" > "$project/scene"
done
grep -q '128 sites, .* 0 bindings' "$work/template/dump"
grep -q '^site 0: parent=None Fragment(0)' "$work/fragment/dump"
grep -qx 'deep leaf' "$work/template/text"
diff -u "$work/template/text" "$work/fragment/text"
diff -u "$work/template/scene" "$work/fragment/scene"
echo 'Template, fragment and incremental compilation agree'
# One extra element must fail, at lowering for a static tree and at mount
# for a scoped tree. Use fresh projects, not cached Gleam interfaces.
for mode in template fragment; do
    project="$work/over-$mode"
    mkdir -p "$project/src"
    cp examples/gleam.toml examples/manifest.toml "$project/"
    sed 's/^glui.Column.*/glui.Column([&])/' "$work/$mode/src/main.gleam" > "$project/src/main.gleam"
    if [ "$mode" = template ]; then
        if (cd "$project" && GLUI_ENTRY=main "$compiler" check) > "$work/error" 2>&1; then exit 1; fi
    else
        (cd "$project" && GLUI_ENTRY=main "$compiler" check)
        if "$vm" "$project/application.glui" --smoke > "$work/error" 2>&1; then exit 1; fi
    fi
    grep -q 'UI nesting limit exceeded' "$work/error"
done
# A real grid trace exercises the inspector and the debugger's JSON budget.
{
    printf 'click_id manual\ninput_at trace | '
    "$vm" build/grid.glui --inspect
    printf 'click_id parse\nsee 节点树\nsee 根节点\nclick_id more\n'
} > "$work/trace.smoke"
"$vm" build/devtools.glui --smoke "$work/trace.smoke"
# Keep the reference build independent of any local Gleam cache or priv links.
mkdir "$work/examples"
cp -R examples/src examples/priv examples/gleam.toml examples/manifest.toml "$work/examples/"
for module in standard language; do
    (cd "$work/examples" && gleam run --target erlang -m "$module") > "$work/reference"
    "$vm" "build/$module.glui" --smoke > "$work/native"
    case "$module" in
        standard) sed -n '/ — /p' "$work/native" | grep -v '^JSON:' > "$work/report" ;;
        language) sed '/^Mounted /d' "$work/native" > "$work/report" ;;
    esac
    diff -u "$work/reference" "$work/report"
    echo "Gleam/Erlang and native results agree: $module"
done
if [ $# = 2 ]; then cp "$GLUI_COMPILER_LOCK" compiler/gleam.lock; fi
