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
unset GLUI_FORCE_FRAGMENT GLUI_DEV
./glui test --project examples
vm="${CARGO_TARGET_DIR:-target}/debug/glui"
if [ -z "${GLUI_COMPILER:-}" ]; then
    CARGO_PROFILE_DEV_DEBUG=0 cargo test --locked --quiet -p gleam-core --lib \
        --manifest-path build/gleam-fork/Cargo.toml --target-dir build/gleam-target glui::
fi
compiler=$(scripts/build.sh --compiler)
sdk_packages='glui glui_shadcn'
for package in $sdk_packages; do
    mkdir -p "$work/packages/$package"
    cp -R "packages/$package/src" "packages/$package/gleam.toml" "$work/packages/$package/"
done
project() {
    mkdir -p "$1/src"
    cp examples/gleam.toml examples/manifest.toml "$1/"
    # All fixtures use the examples lock and the same local SDK config.
    # Avoid resolving the locked stdlib through Hex for every compile pair.
    mkdir -p "$1/build/packages"
    for package in $sdk_packages; do
        fingerprint="examples/build/packages/$package.config_fingerprint"
        if [ -f "$fingerprint" ]; then
            cp -p "$fingerprint" "$1/build/packages/"
        fi
    done
}
compile() (
    cd "$1"
    export GLUI_ENTRY=main GLUI_REACTIVITY_REPORT="$1/report.json"
    if [ "$2" = fragment ]; then export GLUI_FORCE_FRAGMENT=1; fi
    "$compiler" check
)
# Separate Gleam caches, identical source. Semantic fixtures allow a normal
# build to fall back at the root; always verify the forced reference.
compile_pair() {
    for mode in template fragment; do
        dir="$work/$1-$mode"
        project "$dir"
        cp "$2" "$dir/src/main.gleam"
        compile "$dir" "$mode"
    done
    jq -e '.summary.root_fragment and .summary.sites == 1 and .summary.slots == 1
        and .fallbacks[0].reason == "forced_fragment"' "$work/$1-fragment/report.json" >/dev/null
}
pair() {
    compile_pair "$@"
    jq -e '.summary.root_fragment == false' "$work/$1-template/report.json" >/dev/null
}
smoke_pair() {
    "$vm" "$1" --smoke "$3" > "$work/optimized.log"
    "$vm" "$2" --smoke "$3" > "$work/reference.log"
    diff -u "$work/optimized.log" "$work/reference.log"
    echo "Template and reference smoke agree: $3"
}

awk 'BEGIN {
    print "import glui\nimport glui/style"
    print "pub fn init() { 0 }\npub fn update(m, _) { m }"
    print "pub fn view(_) {"
    leaf = "glui.Text(\"deep leaf\")"
    for (i = 0; i < 48; i++) leaf = "glui.Styled(glui.Column([" leaf "]), [style.Gap(2)])"
    for (; i < 127; i++) leaf = "glui.Column([" leaf "])"
    print leaf "\n}"
}' > "$work/deep.gleam"
pair deep "$work/deep.gleam"
for mode in template fragment; do
    dir="$work/deep-$mode"
    pkg="$dir/application.glui"
    "$vm" "$pkg" --dump > "$dir/dump"
    "$vm" "$pkg" --smoke > "$dir/text"
    "$vm" "$pkg" --inspect > "$dir/inspect"
    # Ignore compiler locations and timings, not bounds, styles or parents.
    jq -S '[.nodes[] | del(.source)]' "$dir/inspect" > "$dir/scene"
done
grep -q '128 sites, .* 0 bindings' "$work/deep-template/dump"
grep -q '^site 0: parent=None Fragment(0)' "$work/deep-fragment/dump"
grep -qx 'deep leaf' "$work/deep-template/text"
diff -u "$work/deep-template/text" "$work/deep-fragment/text"
diff -u "$work/deep-template/scene" "$work/deep-fragment/scene"
# One extra element must fail, at lowering for a static tree and at mount
# for a forced fragment.
for mode in template fragment; do
    dir="$work/over-$mode"
    project "$dir"
    sed 's/^glui.Column.*/glui.Column([&])/' "$work/deep.gleam" > "$dir/src/main.gleam"
    if [ "$mode" = template ]; then
        if compile "$dir" "$mode" > "$work/error" 2>&1; then exit 1; fi
    else
        compile "$dir" "$mode"
        if "$vm" "$dir/application.glui" --smoke > "$work/error" 2>&1; then exit 1; fi
    fi
    grep -q 'UI nesting limit exceeded' "$work/error"
done
cat > "$work/anchors.gleam" <<'EOF'
import glui
import glui/anchor
pub type Model { Model(target: String, placement: anchor.Placement) }
pub fn init() { Model("trigger", anchor.placement(anchor.Bottom)) }
pub fn update(m, _: Nil) { m }
pub fn view(m: Model) {
  glui.column([
    glui.text("trigger") |> glui.id("trigger"),
    glui.text("one") |> anchor.attach(anchor.Parent, m.placement),
    glui.text("two") |> anchor.attach(anchor.Id(m.target), m.placement),
  ])
}
EOF
pair anchors "$work/anchors.gleam"
# Placement supplies width, side and alignment; only the second target reads field 0.
jq -e '.summary.fragments == 0 and .summary.static_elements == 4
    and [.slots[] | select(.kind == "derived") | .reads] == [[1],[1],[1],[],[1],[1],[1],[0]]
    and [.slots[] | select(.kind == "attr") | [.reads,.inputs]] ==
        [[[1],[1,2,3]],[[],[0]],[[1],[]],[[1],[8,9,10]],[[],[7]],[[1],[]]]' \
    "$work/anchors-template/report.json" >/dev/null
for mode in template fragment; do
    "$vm" "$work/anchors-$mode/application.glui" --inspect | jq -S '[.nodes[] | del(.source)]' > "$work/anchors-$mode/scene"
done
diff -u "$work/anchors-template/scene" "$work/anchors-fragment/scene"
pair overlays scripts/differential/overlays.gleam
jq -e '.summary.static_elements == 7 and .summary.fragments == 5
    and [.slots[] | select(.kind == "label") | .reads] == [[2],[1]]
    and [.slots[] | select(.kind == "fragment") | .reads] == [[0,1],[0],[0],[0],[0]]' \
    "$work/overlays-template/report.json" >/dev/null
pair menu_markdown scripts/differential/menu_markdown.gleam
jq -e '.summary.static_elements == 9 and .summary.fragments == 4 and .summary.branches == 1
    and [.slots[] | select(.kind == "selector" or .kind == "label") | .reads] == [[0],[2]]
    and [.slots[] | select(.kind == "fragment") | .reads] == [[0],[1],[3]]' \
    "$work/menu_markdown-template/report.json" >/dev/null
for mode in template fragment; do
    GLUI_OVERLAY_FIXTURE="$work/overlays-$mode/application.glui" cargo test --locked -q -p glui --lib compiled_overlay_widgets -- --ignored
    GLUI_MENU_FIXTURE="$work/menu_markdown-$mode/application.glui" cargo test --locked -q -p glui --lib compiled_menu_markdown -- --ignored
done
pair semantics scripts/differential/semantics.gleam
jq -e '[.slots[] | select(.site == 2 or .site == 3) | [.site,.kind,.reads]]
    == [[2,"click",[0]], [3,"click",[1]]]' "$work/semantics-template/report.json" >/dev/null
jq -e '.slots[0].kind == "label" and .slots[0].reads == [2]' \
    "$work/semantics-template/report.json" >/dev/null
jq -e '[.slots | group_by(.site)[] | map(.kind) | select(index("input"))]
    == [["label","input","click"], ["label","input","click"]]' \
    "$work/semantics-template/report.json" >/dev/null
cat > "$work/random.gleam" <<'EOF'
import gleam/float
import glui
pub fn init() { Nil }
pub fn update(m, _: Nil) { m }
fn draw() { float.random() }
fn sample() { float.to_string(draw()) }
pub fn view(_) {
  let x = sample()
  glui.column([glui.text(x), glui.text(x), glui.button("again") |> glui.on_click(Nil)])
}
EOF
compile_pair random "$work/random.gleam"
jq -e '.summary.derived_slots == 0' "$work/random-template/report.json" >/dev/null
pair continuation scripts/differential/continuation.gleam
jq -e '.summary.branches >= 2 and .summary.fragment_sites >= 1
    and any(.slots[]; .kind == "handler")' "$work/continuation-template/report.json" >/dev/null
pair structural scripts/differential/structural.gleam
jq -e '.summary.branches == 1 and .branches[0].shape == "Node"
    and .branches[0].arms == [1,2,3] and .summary.whole_model_slots == 0
    and [.slots[:4][] | [.owner,.kind,.reads]] ==
        [[0,"selector",[0]],[1,"label",[1]],[2,"fragment",[1]],[0,"attr",[0]]]' \
    "$work/structural-template/report.json" >/dev/null
pair branches scripts/differential/branches.gleam
jq -e '.summary.branches == 2 and .summary.subtemplates == 6
    and .summary.fragment_sites == 1 and .fallbacks[0].reason == "dynamic_hint"
    and .branches[0].params == [2,0,0] and .branches[0].arms == [1,4,5]
    and .slots[0].reads == [0,1,4] and .slots[1].reads == [2]
    and .slots[4].reads == [3]' "$work/branches-template/report.json" >/dev/null
pair order_rows scripts/differential/order_rows.gleam
jq -e '.keyed[0].row as $row | .keyed[0].row_fallback_reasons == []
    and .keyed[0].external_model_reads == []
    and ([.slots[] | select(.owner == $row and .kind == "style")] | length) == 5' \
    "$work/order_rows-template/report.json" >/dev/null
pair keyed_order scripts/differential/keyed_order.gleam
jq -e '.summary.keyed_sites == 2 and .summary.whole_row_fragments == 0
    and .keyed[0].external_model_reads == [0,2] and .keyed[0].external_inputs == [0]
    and .keyed[1].row_fallback_reasons == []' "$work/keyed_order-template/report.json" >/dev/null
for fixture in modifiers strict children workload derived lifecycle; do
    compile_pair "$fixture" "scripts/differential/$fixture.gleam"
done
# Move the selector and its arm-local derived slot, keeping the model schema.
project "$work/reload-template"
sed 's/"old:"/"new:"/; /glui.column(\[$/a\
    glui.text(m.name),
' scripts/differential/lifecycle.gleam > "$work/reload-template/src/main.gleam"
compile "$work/reload-template" template
for version in lifecycle reload; do
    jq -e '.summary.root_fragment == false and .summary.derived_slots >= 1
        and any(.branches[]; .shape == "Node")
        and any(.branches[]; .shape == "Children" and .owner != 0)
        and any(.slots[]; .kind == "attr" and .reads == [0])' \
        "$work/$version-template/report.json" >/dev/null
done
jq -e '.summary.handler_slots == 9 and .summary.dynamic_attr_slots == 4
    and .summary.dynamic_style_slots >= 1
    and any(.slots[]; .site == 4 and .kind == "style" and .reads == [0])
    and any(.slots[]; .site == 3 and .kind == "attr" and .reads == [0])' \
    "$work/modifiers-template/report.json" >/dev/null
GLUI_DIFFERENTIAL="$work" cargo test --locked -q -p glui --lib compiled_view_ -- --ignored --nocapture
compile_pair extensions scripts/differential/extensions.gleam
GLUI_DIFFERENTIAL="$work" cargo test --locked -q -p glui --test extensions -- --ignored
# Unsafe lexical prefixes must execute in source order, even for unused lets.
trap_pair() {
    for mode in template fragment; do
        dir="$work/$1-$mode"
        project "$dir"
        cat > "$dir/src/main.gleam" <<EOF
import glui
import gleam/int
pub type Model { Model(a: Int, b: Int) }
pub fn init() { Model(4_000_000_000, 4_000_000_000) }
pub fn update(m, _: Nil) { m }
fn fail(reason: String) -> String { panic as reason }
fn ignore(_: Model) { "constant" }
fn reverse(x, y) { glui.column([glui.text(y), glui.text(x)]) }
fn twice(x) { glui.column([glui.text(x), glui.text(x)]) }
fn drop(x) { glui.column([]) }
fn action(msg) { glui.button("Select") |> glui.on_click(msg) }
fn wrapped(x: String) {
  let body = case fail("selector") {
    "" -> glui.column([glui.text(x)])
    _ -> glui.column([glui.text(fail("arm"))])
  }
  body |> glui.id(fail("id"))
}
pub fn view(model: Model) -> glui.Node(Nil) {
  $3
}
EOF
        compile "$dir" "$mode"
        reason=${4:-scoped_view}
        if [ "$mode" = fragment ]; then reason=forced_fragment; fi
        if [ "$reason" = ordered ]; then
            jq -e '[.slots[].kind] == ["label","derived","label","label"]' "$dir/report.json" >/dev/null
        elif [ "$reason" = branch ]; then
            jq -e '.summary.branches == 1 and .slots[-1].kind == "attr"' "$dir/report.json" >/dev/null
        elif [ "$reason" = local ]; then
            jq -e '(.summary.root_fragment | not) and .summary.branches == 0
                and .summary.fragments == 1' "$dir/report.json" >/dev/null
        elif [ "$reason" = derived ]; then
            jq -e '.slots[0].slot_kind == "derived"' "$dir/report.json" >/dev/null
        else
            jq -e --arg reason "$reason" '.summary.root_fragment and .fallbacks[0].reason == $reason' \
                "$dir/report.json" >/dev/null
        fi
        if "$vm" "$dir/application.glui" --smoke > "$dir/error" 2>&1; then exit 1; fi
        grep -Fq "$2" "$dir/error"
    done
}
trap_pair unused_arg 'strict argument' 'let label = ignore({
    let _ = fail("strict argument")
    model
  })
  glui.text(label)' derived
trap_pair unused boom 'let _ = panic as "boom"
  glui.column([])' derived
trap_pair overflow 'integer multiplication overflow' 'let total = model.a * model.b
  glui.column([glui.text(int.to_string(total))])' derived
trap_pair assertion 'let assert pattern did not match' 'let assert True = model.a == 0
  glui.column([])'
trap_pair reordered 'first failure' 'let a = glui.text(fail("first failure"))
  let b = glui.text(fail("second failure"))
  glui.column([b, a])'
trap_pair middle arm 'let body = case model.a > 0 {
    True -> glui.column([glui.text(fail("arm"))])
    False -> glui.column([])
  }
  let _ = fail("mid")
  body |> glui.style([])'
for flag in True False; do
    expected=arm
    if [ "$flag" = False ]; then expected=id_failure; fi
    trap_pair "outer_$flag" "$expected" "let body = case $flag {
      True -> glui.column([glui.text(fail(\"arm\"))])
      False -> glui.column([])
    }
    body |> glui.id(fail(\"id_failure\"))" branch
done
trap_pair wrapped 'argument first' 'wrapped(fail("argument first"))' derived
trap_pair shell_first 'shell trap' 'let shell = glui.text(fail("shell trap"))
  let layers = case fail("selector trap") {
    "" -> [shell]
    _ -> [shell, glui.text("extra")]
  }
  glui.column(layers) |> glui.id(int.to_string(model.a))' branch
trap_pair shell_middle 'shell trap' 'let shell = glui.text(fail("shell trap"))
  let _ = fail("middle trap")
  let layers = case fail("selector trap") {
    "" -> [shell]
    _ -> [shell, glui.text("extra")]
  }
  glui.column(layers)'
trap_pair multi 'panel first' 'glui.column([{
    let panel = glui.text(fail("panel first"))
    case fail("selector") {
      "" -> glui.row([glui.text(fail("sibling")), panel])
      _ -> panel
    }
  }])' local
trap_pair rollback 'arm first' 'let body = case model.a > 0 {
    True -> glui.text(fail("arm first"))
    False -> glui.text("ok")
  }
  glui.column([glui.row([
    body |> glui.id(int.to_string(model.a)),
    glui.text(fail("sibling")) |> glui.id("other"),
  ])])' local
trap_pair reverse 'first failure' 'let x = "second failure"
  reverse(fail("first failure"), fail(x))' non_primitive_call
trap_pair twice 'once' 'twice(fail("once"))' derived
trap_pair sibling 'first failure' 'glui.column([glui.text(fail("first failure")), {
    let shared = fail("later failure")
    glui.row([glui.text(shared), glui.text(shared)])
  }])' ordered
trap_pair drop 'strict' 'drop(fail("strict"))' non_primitive_call
trap_pair duplicate 'duplicate on_click' 'action(Nil) |> glui.on_click(Nil)' non_primitive_call
# Neither an outer override nor a deferred callback may hide a mount error.
modifier_trap() {
    cat > "$work/$1.gleam" <<EOF
import glui
pub fn init() { Nil }
pub fn update(m, _: Nil) { m }
fn factory() -> fn(String) -> Nil { panic as "callback factory" }
pub fn view(_) -> glui.Node(Nil) { glui.column([$2]) }
EOF
    pair "$1" "$work/$1.gleam"
    jq -e --argjson ranges "${4:-0}" '.summary.fragments == $ranges and
        ([.slots[] | select(.kind == "children")] | length) == $ranges' \
        "$work/$1-template/report.json" >/dev/null
    for mode in template fragment; do
        dir="$work/$1-$mode"
        if "$vm" "$dir/application.glui" --smoke > "$dir/error" 2>&1; then exit 1; fi
        grep -Fq "$3" "$dir/error"
    done
}
modifier_trap unknown 'glui.text("x") |> glui.attr("unknown", "x")' 'unknown UI attribute'
modifier_trap overridden 'glui.button("x") |> glui.attr("disabled", "bad") |> glui.disabled(True)' 'provided string was not'
modifier_trap anchor 'glui.text("x") |> glui.attr("anchor", "bad")' 'invalid anchor side'
modifier_trap spans 'glui.text("x") |> glui.attr("spans", "v1;2")' 'invalid span boundary'
modifier_trap factory 'glui.button("x") |> glui.on("click", factory())' 'callback factory'
modifier_trap child_first 'glui.column([glui.text(panic as "child first")]) |> glui.on("click", factory())' 'child first'
modifier_trap style_order 'glui.column([glui.text(panic as "child first")]) |> glui.style(panic as "style second")' 'child first'
modifier_trap prefix_first 'glui.row([glui.text(panic as "prefix first"), ..panic as "tail second"]) |> glui.style(panic as "style last")' 'prefix first' 1
modifier_trap tail_first 'glui.row([glui.text("prefix"), ..panic as "tail first"]) |> glui.style(panic as "style last")' 'tail first' 1
modifier_trap key_first 'glui.text("x") |> glui.attr(panic as "key first", panic as "value second") |> glui.id("stable")' 'key first'
modifier_trap event_first 'glui.text("x") |> glui.listen(panic as "event first", panic as "capture second", fn(_) { #(Nil, False) })' 'event first'
cat > "$work/layout.gleam" <<'EOF'
import glui
import glui/style as s
import glui_shadcn/card
import glui_shadcn/layout
import glui_shadcn/typography as t
pub type Model { Model(a: String, b: String) }
pub fn init() { Model("outer", "inner") }
pub fn update(m, _: Nil) { m }
fn wrap(x, y) { layout.row([t.text(x <> y), t.muted(y)]) }
pub fn view(model: Model) -> glui.Node(Nil) {
  let x = model.a
  layout.column([
    t.heading(1, "Title"),
    wrap(model.b, x) |> glui.style([s.gap(7)]),
    layout.stack([card.header([t.text(model.a)])]),
    layout.section([card.content([layout.spacer()])]),
    layout.box([layout.row([])]),
    layout.grid(0, [t.text("static")]),
  ])
}
EOF
pair layout "$work/layout.gleam"
jq -e '.summary.static_elements == 15 and .summary.fragments == 0
    and [.slots[] | select(.kind == "label") | .reads] == [[0,1],[0],[0]]' \
    "$work/layout-template/report.json" >/dev/null
for mode in template fragment; do
    dir="$work/layout-$mode"
    "$vm" "$dir/application.glui" --inspect > "$dir/inspect"
    jq -S '[.nodes[] | del(.source)]' "$dir/inspect" > "$dir/scene"
    "$vm" "$dir/application.glui" --smoke > "$dir/text"
    grep -qx innerouter "$dir/text"
done
diff -u "$work/layout-template/text" "$work/layout-fragment/text"
diff -u "$work/layout-template/scene" "$work/layout-fragment/scene"
pair keyed scripts/differential/keyed.gleam
jq -e '.keyed[0].row as $row | .summary.keyed_sites == 1 and .keyed[0].external_model_reads == [1]
    and .keyed[0].whole_row_fragment == false
    and any(.branches[]; .owner == $row and .shape == "Node")' "$work/keyed-template/report.json" >/dev/null
# Identity string keys reuse the items register. Only the final pair is packed.
"$vm" "$work/keyed-template/application.glui" --dump > "$work/keyed.dump"
awk -v slot="$(jq '.keyed[0].list' "$work/keyed-template/report.json")" '
    /^fn / { active = ($3 == "view$slot" slot "/1") }
    active && /Closure|Builtin|Call|Apply/ { exit 1 }
    active && /MakeVariant/ { pairs++ }
    END { if (pairs != 1) exit 1 }
' "$work/keyed.dump"
smoke_pair "$work/keyed-template/application.glui" "$work/keyed-fragment/application.glui" \
    scripts/differential/keyed.smoke

# Keep the compiler alive across a body-only edit in an imported module.
# Wait for publication before editing; never race a compiler with a sleep.
project "$work/incremental"
project "$work/clean"
project "$work/spread"
for edit in two-arm three-arm reordered empty-arm multi-arm nested row-name row-email; do
    project "$work/$edit"
done
(
    cd "$work/incremental"
    cat > src/main.gleam <<'EOF'
import glui
import helper
pub fn init() { helper.Model("first", "second") }
pub fn update(m: helper.Model, swap: Bool) {
  case swap {
    True -> helper.Model(m.email, m.name)
    False -> helper.Model(m.name, "unrelated")
  }
}
fn outer(m: helper.Model) { helper.format_user(m) }
fn tail(m: helper.Model) { [glui.text("tail:" <> m.email)] }
pub fn view(m: helper.Model) {
  glui.column([
    helper.label(m),
    glui.text("outer:" <> outer(m)),
    glui.button("swap") |> glui.on_click(True),
    glui.button("email") |> glui.on_click(False),
    glui.row([glui.text("a"), glui.text("b")]),
  ])
}
EOF
    cat > src/helper.gleam <<'EOF'
import glui
pub type Model { Model(name: String, email: String) }
pub fn format_user(m: Model) {
  let render = fn() { m.name }
  render()
}
pub fn label(m: Model) { glui.text(m.name) }
EOF
    touch -t 202001010000 src/helper.gleam src/main.gleam
    mkfifo requests responses
    GLUI_DEV=1 GLUI_ENTRY=main GLUI_REACTIVITY_REPORT="$PWD/report.json" \
        "$compiler" check < requests > responses &
    pid=$!
    exec 3>requests 4<responses
    ready() {
        while IFS= read -r line <&4; do
            case "$line" in
                @glui:ready) return 0 ;;
                @glui:error) cat diagnostic.txt >&2; return 1 ;;
            esac
        done
        return 1
    }
    ready
    cp application.glui before.glui
    jq -e '[.slots[] | select(.kind == "label") | .reads] == [[0], [0]]' report.json >/dev/null
    sed 's/m\.name/m.email/; s/{ glui.text(m.email) }/{ let name = case m.email { "" -> "" other -> other }\n  glui.text(name) }/' src/helper.gleam > edited
    mv edited src/helper.gleam
    printf '\n' >&3
    ready
    jq -e '[.slots[:3][] | [.kind,.reads,.inputs]] ==
        [["derived",[1],[]], ["label",[],[0]], ["label",[1],[]]]' report.json >/dev/null
    cp src/*.gleam "$work/clean/src/"
    compile "$work/clean" template
    cmp "$work/clean/application.glui" application.glui
    cmp "$work/clean/report.json" report.json
    cp application.glui helper.glui

    sed 's/glui.text("b")/..tail(m)/' src/main.gleam > edited
    mv edited src/main.gleam
    printf '\n' >&3
    ready
    jq -e '.summary.root_fragment == false and
        [.slots[] | select(.kind == "children") | .reads] == [[1]]' report.json >/dev/null
    cp src/*.gleam "$work/spread/src/"
    compile "$work/spread" template
    cmp "$work/spread/application.glui" application.glui
    cmp "$work/spread/report.json" report.json

    compare_edit() {
        clean="$work/$1"
        sed "s/glui.row(\\[glui.text(\"a\"), ..tail(m)\\])/$2/" \
            "$work/spread/src/main.gleam" > edited
        mv edited src/main.gleam
        printf '\n' >&3
        ready
        cp src/*.gleam "$clean/src/"
        compile "$clean" template
        cmp "$clean/application.glui" application.glui
        cmp "$clean/report.json" report.json
    }
    compare_edit two-arm 'case m.name { "" -> glui.text("empty") x -> glui.text(x) }'
    jq -e '.branches[0].params == [0,1]' report.json >/dev/null
    cases='"a" <> rest -> glui.text(rest) "b" -> glui.text("b") _ -> glui.row([])'
    compare_edit three-arm "{ let body = case m.name { $cases }\\n body |> glui.id(m.name) |> glui.style([]) }"
    jq -e '.branches[0].params == [1,0,0]' report.json >/dev/null
    cases='"b" -> glui.text("b") "a" <> rest -> glui.text(rest) _ -> glui.row([])'
    compare_edit reordered "{ let body = case m.name { $cases }\\n body |> glui.id(m.email) |> glui.style([]) }"
    jq -e '.branches[0].params == [0,1,0] and any(.slots[]; .kind == "attr" and .reads == [1])' report.json >/dev/null
    for shape in empty multi; do
        roots='[]'
        if [ "$shape" = multi ]; then roots='[glui.text(x), glui.text("extra")]'; fi
        compare_edit "$shape-arm" "glui.row(case m.name { \"\" -> [] x -> $roots })"
        jq -e '.summary.children_branches == 1' report.json >/dev/null
    done
    compare_edit nested '{ let body = case m.name { "" -> glui.row([]) x -> glui.row(case m.email { "" -> [] y -> [glui.text(x), glui.text(y)] }) }\n body |> glui.id(m.name) }'
    jq -e '[.branches[].shape] == ["Node","Children"] and .branches[1].owner != 0' report.json >/dev/null
    for field in name email; do
        compare_edit "row-$field" "glui.keyed_list_by([\"a\"], fn(k) { k }, fn(k) { glui.text(k <> m.$field) })"
        if [ "$field" = name ]; then index=0; else index=1; fi
        jq -e ".keyed[0].external_model_reads == [$index]" report.json >/dev/null
    done
    exec 3>&-
    wait "$pid"
)
echo 'Incremental child spread and clean compilation agree'
printf 'see first\nsee outer:first\nclick email\nsee outer:first\nclick swap\nsee outer:unrelated\n' > "$work/before.smoke"
GLUI_SLOT_TRACE="$work/turns" "$vm" "$work/incremental/before.glui" --smoke "$work/before.smoke"
jq -se '.[-2].executed_slots == [] and .[-1].executed_slots == [0, 1]' "$work/turns" >/dev/null
printf 'see second\nabsent first\nclick swap\nsee first\nabsent second\n' > "$work/helper.smoke"
smoke_pair "$work/clean/application.glui" "$work/incremental/helper.glui" "$work/helper.smoke"
GLUI_SLOT_TRACE="$work/edited-turns" "$vm" "$work/incremental/helper.glui" --smoke "$work/helper.smoke"
jq -se '.[-1].executed_slots == [0, 1, 2]' "$work/edited-turns" >/dev/null
echo 'Incremental helper edit and clean compilation agree'

entries='counter todos data showcase editor'
for entry in $entries; do
    GLUI_REPO="$PWD" GLUI_COMPILER="$compiler" GLUI_BUILD_OUTPUT="$work/reference-build" \
        GLUI_FORCE_FRAGMENT=1 "$vm" --sdk build --project examples --entry "$entry" >/dev/null
    smoke_pair "build/$entry.glui" "$work/reference-build/$entry.glui" "examples/test/$entry.smoke"
done
./glui inspect --project examples --entry data > "$work/snapshot.json"
jq -e '.nodes | type == "array" and length > 0' "$work/snapshot.json" >/dev/null
# Keep the reference build independent of any local Gleam cache or priv links.
mkdir -p "$work/examples/build/packages"
cp -R examples/src examples/priv examples/gleam.toml examples/manifest.toml "$work/examples/"
# Carry only the local config fingerprints so Gleam can reuse the lock offline.
for package in $sdk_packages; do
    cp -p "$work/clean/build/packages/$package.config_fingerprint" "$work/examples/build/packages/"
done
# Each entry needs its own typed module cache, as in the SDK builds above.
for entry in $entries; do
    GLUI_COMPILER="$compiler" GLUI_REACTIVITY_REPORT="$work/$entry.json" \
        scripts/build.sh --check --project "$work/examples" --entry "$entry"
done
jq -e '.summary.root_fragment == false and .summary.fragments == 0 and .summary.derived_slots == 0' "$work/counter.json" >/dev/null
# Results, actions and status, plus the nested clear-completed case in actions.
jq -e '.summary.root_fragment == false and .summary.branches == 4
    and .summary.keyed_sites == 1 and .summary.whole_row_fragments == 0
    and .keyed[0].owner == .branches[0].arms[3] and .keyed[0].row_fallback_reasons == []
    and [.branches[] | select(.owner == 0 and .shape == "Node") | .arms | length] == [4,2,4]' \
    "$work/todos.json" >/dev/null
# The four modes share a derived viewport, independent of the selected rows.
jq -e '.summary.root_fragment == false and .summary.branches == 3
    and .summary.children_branches == 1
    and [.branches[] | select(.owner == 0 and .shape == "Node") | .arms | length] == [4]
    and .slots[0].slot_kind == "derived" and .slots[0].reads == [0,1,2,3]
    and (.slots[0].source | startswith("data.gleam:219:"))
    and any(.slots[]; .kind == "selector" and .reads == [3])
    and any(.slots[]; .kind == "fragment" and .inputs == [0])' "$work/data.json" >/dev/null
# Only the notice selector reads banner; changing it must skip the shell.
jq -e '.summary.root_fragment == false and .summary.whole_model_slots == 0
    and .summary.branches == 1 and .summary.children_branches == 1
    and .branches[0].params == [0,1]
    and .slots[.branches[0].selector].reads == [3]
    and [.slots[] | select(.owner == 0 and .kind == "fragment") | .reads] ==
        [[0,1,2,4,5,6,7,8,9,10]]' "$work/showcase.json" >/dev/null
GLUI_SHOWCASE_FIXTURE="$PWD/build/showcase.glui" cargo test --locked -q -p glui --lib compiled_showcase -- --ignored
# The preview is the only fragment. The split branch owns the native input.
jq -e '.summary.root_fragment == false and .summary.whole_model_slots == 0
    and .summary.branches == 1 and .summary.fragment_sites == 1
    and .branches[0].shape == "Node" and .slots[.branches[0].selector].reads == [4]
    and any(.slots[]; .site == 0 and .kind == "style" and .reads == [3])
    and any(.slots[]; .kind == "fragment" and .reads == [6])
    and [.slots[] | select(.kind == "input") | .owner] == [.branches[0].arms[0]]' \
    "$work/editor.json" >/dev/null
GLUI_EDITOR_FIXTURE="$PWD/build/editor.glui" cargo test --locked -q -p glui --lib compiled_editor -- --ignored
for module in standard language; do
    dir="$work/$module"
    project "$dir"
    cp "scripts/differential/$module.gleam" "$dir/src/"
    (cd "$dir" && GLUI_ENTRY="$module" "$compiler" check)
    "$vm" "$dir/application.glui" --smoke "scripts/differential/$module.smoke"
    (cd "$dir" && gleam run --target erlang -m "$module") > "$work/reference"
    "$vm" "$dir/application.glui" --smoke > "$work/native"
    case "$module" in
        standard) sed -n '/ — /p' "$work/native" | grep -v '^JSON:' > "$work/report" ;;
        language) sed '/^Mounted /d' "$work/native" > "$work/report" ;;
    esac
    diff -u "$work/reference" "$work/report"
    echo "Gleam/Erlang and native results agree: $module"
done
if [ $# = 2 ]; then cp "$GLUI_COMPILER_LOCK" compiler/gleam.lock; fi
