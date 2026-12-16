# Contributing to Glui

Thank you for your interest in contributing to Glui. Before making large architectural changes, please open an issue to discuss the design and scope.

## Prerequisites

All platforms need:

- Rust & Cargo (Rust edition 2024)
- Standard POSIX shell utilities (`curl`, `tar`, `patch`, `sha256sum` or `shasum`, `awk`, `sed`)
- Network access on the first build to download the pinned Gleam source tarball (`compiler/gleam.lock`) and `gleam_stdlib`

Platform-specific packages:

- **Linux (Ubuntu/Debian)**:
  ```sh
  sudo apt-get install -y pkg-config libxkbcommon-dev libwayland-dev libdbus-1-dev
  ```
  Common system fonts are required for text rendering and smoke tests. For local Linux packaging, also install `rpm`, `desktop-file-utils`, and `appimagetool` (or set `GLUI_APPIMAGETOOL`).
- **macOS**: Xcode Command Line Tools (`codesign` and `ditto` are used for `.app` packaging).
- **Windows**: Git Bash for checkout scripts, MSVC Rust toolchain, and optionally Inno Setup 6 (`ISCC.exe` / `GLUI_ISCC`) for `.exe` installers. Set `git config core.autocrlf false` in the checkout.
- **Optional — compiler Erlang parity**: Official `gleam` and Erlang/OTP for running full differential checks in `scripts/check-compiler.sh`.
- **Optional — Web Showcase & Playground**: `wasm32-unknown-unknown` target, `wasm-pack`, Node.js & `npm`, Python 3 with `fontTools` (`pyftsubset`), and system DejaVu + Noto CJK/Arabic fonts. See [docs/web.md](docs/web.md).

## Development Workflow

Read [docs/architecture.md](docs/architecture.md) for how the Rust crates, Gleam SDK, patched compiler, and web target fit together.

### Core Checks (run before opening a PR)

```sh
cargo test --locked --workspace
cargo check --locked --no-default-features
./glui test
```

### Targeted Checks (run when your change touches the area)

- **Compiler or reactivity changes (`compiler/`, `crates/bytecode/`, `crates/vm/`, `crates/runtime-core/`)**:
  ```sh
  ./scripts/check-compiler.sh
  ```
- **Examples**: Run the matching smoke test, for example `./glui test --entry showcase`. For browser examples, keep source files, bundled assets and capabilities in [web/examples.json](web/examples.json) in sync with the entry.
- **Web runtime, WASM compiler, or `web/` frontend**:
  ```sh
  ./scripts/build-web.sh
  node web/tests/compiler-parity.mjs
  ```
- **Packaging / SDK staging**:
  ```sh
  ./glui sdk /tmp/glui-sdk
  ```

## Guidelines

- **Keep ABI & compiler contracts in sync**: Any change to SDK constructors in `packages/glui/src/glui{,/style,/effect,/subscription}.gleam` must match `crates/bytecode/src/abi.rs` (`SCHEMAS`) and `compiler/lower/contract.rs`.
- **Keep `compiler/gleam.patch` minimal**: Put Glui-specific compiler logic in `compiler/` rather than editing upstream Gleam files directly. To upgrade the pinned Gleam version, use `./scripts/check-compiler.sh VERSION SOURCE_SHA256`—do not hand-edit `compiler/gleam.lock`.
- **Test observable behavior**: Add or update `.smoke` tests (preferring `a11y`, `selection`, `scroll_pos`, and semantic assertions over brittle full-window text screenshots) or Rust unit/integration tests for regressions and boundary invariants.
- **Keep documentation truthful**: Update the single home of any changed command, permission, env var, or behavior in `docs/`. Note that `scripts/stage-sdk.sh` copies `docs/distribution.md` directly into staged SDK archives as `README.md`, so `docs/distribution.md` must stay self-contained without relative links to other repository files.
- **Commit style**: Use [Conventional Commits](https://www.conventionalcommits.org/) (for example `feat(i18n): ...`, `fix(runtime-core): ...`, `refactor(widgets)!: ...`, `docs: ...`).

## Licensing

Glui is licensed under the [Apache License, Version 2.0](LICENSE). Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Glui is licensed under Apache-2.0, without any additional terms or conditions.
