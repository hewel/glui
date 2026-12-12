#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
bun ./build.mjs --profile
cargo build --release --locked --features gui-bench --example dashboard
# Reuse the runner's pinned dependencies, layout checks, probes and timing definitions.
# The private crate replaces only the matrix and step selection, never the user's app.
runner=$(realpath ../../gui-bench/runner)
probe=$PWD/build/probes
mkdir -p "$probe/src/scenarios"
cp "$runner/Cargo.toml" "$runner/Cargo.lock" "$probe/"
for module in cell dashboard frameworks limits phases steps; do
    ln -sf "$runner/src/$module.rs" "$probe/src/"
done
ln -sf "$runner/src/scenarios/mod.rs" "$probe/src/scenarios/"
ln -sf "$PWD/profile/probes/main.rs" "$probe/src/"
ln -sf "$PWD/profile/probes/measure.rs" "$probe/src/scenarios/"
for codec in json direct numeric frame; do
    mkdir -p "$probe/$codec"
    bin=$probe/$codec/effect-blitz-bench
    printf '#!/bin/sh\nexport BLITZ_CODEC=%s\nexec "$(dirname "$0")/../../../target/release/examples/dashboard" "$@"\n' "$codec" > "$bin"
    chmod +x "$bin"
done
env -u CARGO_PROFILE_RELEASE_DEBUG cargo run --locked --release --manifest-path "$probe/Cargo.toml" --target-dir "$probe/target"
bun ./profile/native.mjs
