# Gleam UI architecture

`.gleam` → `gleamc-ui` → `.gui` (GGUI v4) → `gleam-ui`

The compiler type-checks the project and lowers the module selected by `GLEAM_UI_ENTRY` into a UI template, executable bytecode and assets. The runtime loads the package from a file or an embedded executable. The VM evaluates application logic; the runtime handles events, layout, painting and platform services.

## Repository layout

| Directory | Responsibility |
| --- | --- |
| `crates/bytecode/` | `gleam-ui-bytecode`: shared package format and encoding |
| `crates/vm/` | `gleam-ui-vm`: program verification and execution |
| `crates/runtime/` | `gleam-ui`: desktop runtime, headless tools, SDK commands and packaging |
| `compiler/` | Upstream Gleam pin, patch and native lowering passes |
| `packages/ui/` | Gleam UI API, components and Lusx styles |
| `examples/` | Runnable Gleam project, assets and entry-matched smoke scenarios |
| `templates/starter/` | Source and smoke test for `gleam-ui new` |
| `scripts/` | Checkout bootstrap, SDK staging and compiler compatibility checks |
| `docs/` | Architecture and [distribution guide](distribution.md) |

## Develop and verify

From the checkout, run `./gleam-ui check --entry gallery` to check native compilation without building the runtime. Run `./gleam-ui dev --entry gallery` for live edits. Dev links the project's `src/` into a temporary build and watches local dependencies. SDK builds copy sources instead. Both isolate compiler caches from normal Gleam builds.

Cargo defaults to the runtime. Use `--workspace` to include the bytecode and VM tests:

```sh
cargo test --locked --workspace
cargo check --locked --no-default-features
./gleam-ui test
```

Use `./gleam-ui test --entry todos` for one scenario. With Gleam and Erlang installed, `./scripts/check-compiler.sh` also checks a debugger trace and compares native results with Erlang. For an upstream upgrade, pass `VERSION SOURCE_SHA256`; the script updates `compiler/gleam.lock` only after the checks pass.
