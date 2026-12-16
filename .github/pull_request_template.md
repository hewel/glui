## Summary

<!-- Briefly describe what this PR changes and why. -->

## Verification

- [ ] `cargo test --locked --workspace`
- [ ] `cargo check --locked --no-default-features`
- [ ] `./glui test`
- [ ] `./scripts/check-compiler.sh` (if touching `compiler/`, `crates/bytecode/`, `crates/vm/`, or `crates/runtime-core/`)
- [ ] `./glui i18n --input examples/locales --output examples/src/example_messages.gleam --default en --check` (if touching example locales)
- [ ] `./scripts/build-web.sh && node web/tests/compiler-parity.mjs` (if touching `web/`, `crates/runtime-web/`, or `compiler/wasm/`)

## Notes

<!-- Call out breaking changes, ABI updates, or follow-up documentation updates. -->
