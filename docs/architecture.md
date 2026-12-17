# Glui Architecture

```text
.gleam  ──▶  gluic (patched Gleam + lowering)  ──▶  .glui (GLUI v8)  ──▶  glui (desktop)
                                                                      └──▶  glui-runtime-web (WASM)
```

The compiler (`gluic`) runs Gleam's standard type checker and lowers the module selected by `GLUI_ENTRY` into a single `GLUI v8` package containing static UI templates, register bytecode, permissions, and bundled `priv/` assets. The runtime loads that package from disk, an embedded executable payload, or in-memory bytes in the browser. `glui-vm` evaluates application logic and reactive slots under work and memory budgets; `glui-runtime-core` manages template reconciliation, layout (`taffy`), text shaping (`parley`), vector/image/SVG/Markdown rendering, and abstract effects; host crates (`glui` on desktop and `glui-runtime-web` in browsers) wire up windowing, rendering backends, accessibility, and platform services.

For a detailed walkthrough of how model changes flow to individual UI bindings, see [Compile-Time Reactivity](reactivity.md).

## Repository Layout

| Path | Responsibility |
| --- | --- |
| `crates/bytecode/` | `glui-bytecode`: `GLUI v8` wire format (`HEADER = "GLUI\x08"`, CRC32 + bounded `bincode`), template/keyframe/program types, and shared constructor ABI (`abi::SCHEMAS`) |
| `crates/vm/` | `glui-vm`: bytecode & template dominance verifier (`ExecutionPlan`), deterministic register VM, bounded equality, persistent sequences, JSON codec, and stdlib builtins |
| `crates/runtime-core/` | `glui-runtime-core`: portable `Session` & `App`, reactive planning/publishing, declarative animation engine (`app/animation/`), `HostedSurface` (`surface/`), layout & anchor solver, text editing/IME, paint list generation, and abstract `EffectBackend` |
| `crates/runtime/` | `glui`: desktop runtime (`winit`, `wgpu-gui` / `vello-gpu` / CPU renderers, AccessKit, sandboxed effects, `HostRegistry`, `sidecar`), local IPC inspector, headless `.smoke`/`bench`/`snapshot`, CLI, and OS packaging |
| `crates/runtime-web/` | `glui-runtime-web`: WebAssembly browser host (`WebApp`, `WebHost`, `MemoryStorage`, `WebCapabilities`) rendering to `<canvas>` 2D via `anyrender_vello_cpu` |
| `compiler/` | Upstream Gleam version/checksum pin (`gleam.lock`), minimal upstream patch (`gleam.patch`), native view/bytecode lowering passes, in-memory `CompileSession`, and WASM compiler bindings (`compiler/wasm/`) |
| `packages/glui/` | Core Gleam SDK, zero-style `glui/headless/*` primitives, and Gleam unit tests |
| `packages/glui_shadcn/` | Optional styled components and theme presets; depends on `glui`, never the reverse |
| `examples/` | 12 runnable example apps (`src/`), bundled media (`priv/assets/`), and entry-matched smoke tests (`test/*.smoke`) |
| `templates/starter/` | Minimal standalone counter project (`src/main.gleam`, `test/main.smoke`) scaffolded by `glui new` |
| `web/` | Vite + TypeScript Web Showcase, CodeMirror 6 in-browser Playground, font subsetting/packaging script (`showcase.py`), and WASM compiler parity tests |
| `site/` | Lustre + Tailwind CSS v4 bilingual official website and documentation SPA generated from `docs/*.md` (`site/build.sh`) |
| `scripts/` | Checkout bootstrap (`build.sh`), Gleam fork preparation (`prepare-gleam.sh`), SDK staging (`stage-sdk.sh`), Web/WASM builds (`build-web.sh`), and compiler differential verification (`check-compiler.sh`, `differential/`) |
| `glui` | Root POSIX shell wrapper that builds the checkout compiler/runtime and dispatches SDK commands |
| `docs/` | Getting started, architecture, reactivity, components, effects/security, i18n, testing/debugging, web, and distribution guides |

## Component Layers

1. **Core** supplies nodes (`glui`, including `rich_text`, `surface`, and `lifecycle`), styling (`glui/style` with declarative transitions/motion/continuous corners, `glui/theme`), positioning (`glui/anchor`), resources and graphics (`glui/assets`, `glui/canvas`, `glui/gestures`, `glui/motion`), platform & data utilities (`glui/effect`, `glui/subscription`, `glui/window`, `glui/native`, `glui/i18n`, `glui/data`, `glui/markdown`, `glui/json`, `glui/iterator`), and form logic (`glui/validation`, `glui/rows`, `glui/date`, `glui/time`, `glui/color`).
2. **Headless behavior** ships in the same package under [`glui/headless/`](../packages/glui/src/glui/headless/) (26 modules). `part`, `collection`, `navigation`, `typeahead`, `disclosure`, `presence`, and `layer` support controls (`checkbox`, `switch`, `toggle`, `collapsible`, `radio_group`, `tabs`, `toggle_group`, `slider`, `accordion`) and floating or composite widgets (`tooltip`, `popover`, `dialog`, `toast`, `select`, `menu`, `menubar`, `combobox`, `command`). `ui` coordinates related controls within one application domain. None of these modules chooses a visual theme.
3. **Styled presets** live in [`glui_shadcn`](../packages/glui_shadcn/). Its 45 accessible widget modules (alongside `layout`, `markdown`, `theme`, `tokens`, and `typography`) use core nodes for presentation, `corners_continuous`, and built-in declarative transitions/motion on top of headless primitives rather than implementing a second set of state machines. Semantic tokens and theme presets set shared defaults; ADT variants and typed style slots customize individual components.

See [Components](components.md) for package setup, Elm-style state management, and migration.

## Compiler Integration & ABI Compatibility

Instead of maintaining a full fork of Gleam in-tree, Glui pins an exact upstream Gleam release tarball and SHA-256 in [`compiler/gleam.lock`](../compiler/gleam.lock) and applies [`compiler/gleam.patch`](../compiler/gleam.patch) during build preparation (`scripts/prepare-gleam.sh`). The patch links `compiler/` into `compiler-core` (and `compiler/wasm/` into `compiler-wasm`) and triggers native lowering whenever `GLUI_ENTRY` is set with `Codegen::None`.

- **Bytecode & ABI versioning**: SDK `0.3.0` targets `GLUI v8` (`b"GLUI\x08"`). Constructor layouts for `glui`, `glui/style`, `glui/motion`, `glui/effect`, `glui/subscription`, and `glui/internal/sub` are defined once in [`crates/bytecode/src/abi.rs`](../crates/bytecode/src/abi.rs) (`SCHEMAS`) and verified at compile time by [`compiler/lower/contract.rs`](../compiler/lower/contract.rs) (`verify_abi`).
- **Keep tool versions aligned**: Always keep `gluic`, `glui`, and the `glui` Gleam package on the same release version, and rebuild `.glui` packages after upgrades rather than mixing ABI versions.

## Runtime Boundaries (Desktop vs. Web)

Both desktop and browser hosts embed the same `glui-runtime-core` `Session` and `glui-vm` engine, differing only in presentation and `EffectBackend`:

- **Desktop (`crates/runtime/`)**: Uses `winit` for windows/input, AccessKit for screen readers, and selects a renderer in preference order:
  1. `wgpu-gui` (default GPU): direct-to-swapchain WGSL pipeline with glyph, vector, and texture atlases.
  2. `vello-gpu` (`GLUI_RENDERER=vello` or automatic GPU fallback): `anyrender_vello` compute pipeline with Vulkan pipeline caching.
  3. `cpu` (`GLUI_RENDERER=cpu`, builds compiled with `GLUI_GPU=0` / `--no-default-features`, or automatic fallback): `anyrender_vello_cpu` + `softbuffer` with dirty-region tracking.
- **Web (`crates/runtime-web/`)**: Uses `anyrender_vello_cpu` to rasterize into an HTML `<canvas>` `ImageData` buffer, paired with an in-memory `MemoryStorage` backend and browser-safe `WebCapabilities`. See [Web Showcase & Playground](web.md).

## Source Staging & Incremental Builds

Compiler invocations are isolated from standard Gleam `build/` directories so native builds do not conflict with Erlang or JavaScript targets:

- **Checkout `./glui check`**: `scripts/build.sh` creates a temporary staging directory, symlinks `src/` on Unix (or copies it on Windows), rebases relative `path` dependencies in `gleam.toml` / `manifest.toml`, and runs `gluic check` without compiling the desktop runtime.
- **Live development (`dev` / `preview`)**: `crates/runtime/src/dev.rs` stages the project into a temporary directory by symlinking `src/` on Unix or creating an NTFS junction on Windows, then watches `gleam.toml`, `manifest.toml`, `src/`, `priv/`, and transitive local `path` dependencies for incremental rebuilds.
- **Non-dev SDK commands (`check`, `build`, `test`, `run`, `dump`, `inspect`, `snapshot`, `bench`, `diagnostics`, `package`)**: `crates/runtime/src/distribution/sdk.rs` recursively copies `src/` into a temporary staging directory (rejecting symlinks) before compiling.

## Develop and Verify

Cargo's default member is `crates/runtime`. Pass `--workspace` to test `glui-bytecode`, `glui-vm`, `glui-runtime-core`, `glui`, and `glui-runtime-web` together:

```sh
cargo test --locked --workspace
cargo check --locked --no-default-features
./glui test
```

Additional targeted checks:

- **Single example check (compiler only)**: `./glui check --entry showcase`
- **Single smoke scenario**: `./glui test --entry todos` (or `./glui test --entry motion` for declarative animations)
- **Compiler differential suite**: `./scripts/check-compiler.sh` runs `gleam-core`'s `glui::` unit tests, verifies template vs. `GLUI_FORCE_FRAGMENT=1` equivalence across `scripts/differential/` fixtures and key examples, tests strict trap order and incremental `GLUI_DEV=1` reloads, and (when Gleam + Erlang are installed) compares native output against `gleam run --target erlang` for `standard` and `language`.
- **Web Showcase & WASM compiler parity**: `./scripts/build-web.sh && node web/tests/compiler-parity.mjs` (see [Web Showcase & Playground](web.md)).
- **Official website & docs SPA**: `./site/build.sh` (requires Gleam + Erlang/OTP + `rebar3`).

### Upgrading Upstream Gleam

To test and adopt a newer upstream Gleam release, pass the version and tarball SHA-256 to `check-compiler.sh`:

```sh
./scripts/check-compiler.sh VERSION SOURCE_SHA256
```

The script tests the candidate toolchain via a temporary lockfile and updates `compiler/gleam.lock` only after every native, differential, and Erlang parity check passes.
