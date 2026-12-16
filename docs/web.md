# Web Showcase & Playground

Glui's portable `glui-runtime-core` and `glui-vm` crates also compile to WebAssembly so the same Gleam applications can run in a browser—both as a precompiled static **Web Showcase** and as an interactive multi-file **Playground** that compiles Gleam to `GLUI v7` bytecode inside a Web Worker.

## Architecture

| Component | Path | Role |
| --- | --- | --- |
| Web Runtime | [`crates/runtime-web/`](../crates/runtime-web/) | `glui-runtime-web` (`WebApp`, `WebHost`, `WebEffects`, `MemoryStorage`): runs `.glui` packages on an HTML `<canvas>` using `anyrender_vello_cpu` (`ImageData`), DOM pointer/keyboard/IME input, `requestAnimationFrame` scheduling, and browser media preferences (`prefers-color-scheme`, `prefers-reduced-motion`, `prefers-contrast`, `navigator.language`). |
| WASM Compiler | [`compiler/wasm/`](../compiler/wasm/) | `glui-compiler-wasm` (`GluiCompiler`): wraps in-memory `DependencySnapshot` + `CompileSession` so Gleam sources and `priv/` assets compile to owned `Uint8Array` `GLUI v7` bytes with UTF-16 `DiagnosticSpan`s. Built with an 8 MiB WASM stack (`-zstack-size=8388608`). |
| Web Frontend | [`web/`](../web/) | Vite + TypeScript frontend (`web/src/`): hash-routed showcase shell, theme/locale/reduced-motion controls, CodeMirror 6 multi-file editor, lazy Web Worker compiler client (300 ms debounce, 15 s watchdog with retry), and live `replacePackage` hot-reload. |
| Showcase Packager | [`web/showcase.py`](../web/showcase.py) | Compiles curated examples from [`web/examples.json`](../web/examples.json), bundles sources and `priv/` assets with content hashes, subsets system fonts (`pyftsubset`) with license notices, and emits `web/generated/manifest.json`. |

## Prerequisites

Building the full Web Showcase & Playground locally requires:

- Rust + Cargo with the `wasm32-unknown-unknown` target
- `wasm-pack`
- Node.js & `npm`
- Python 3 with `fontTools` (`pyftsubset`)
- System fonts installed under `/usr/share/fonts/` with corresponding license files under `/usr/share/licenses/` (`DejaVuSans.ttf`, `DejaVuSansMono.ttf`, `NotoSansCJK-Regular.ttc`, `NotoSansArabic-Regular.ttf`)

## Building, Running & Verifying

### Full Static Build (Showcase + Playground)

```sh
./scripts/build-web.sh
```

`scripts/build-web.sh` runs `scripts/build-showcase.sh` (which builds `glui-runtime-web`, compiles the catalog examples, builds `glui-compiler-wasm` + `dependencies.json`, and subsets fonts into `web/generated/`), then installs npm dependencies and builds `web/dist/`.

To build a **showcase-only** bundle without the in-browser compiler (hiding the Playground editor):

```sh
GLUI_WEB_COMPILER=0 ./scripts/build-web.sh
```

### Local Development Server

Prepare generated assets first, then run Vite's dev server:

```sh
./scripts/build-showcase.sh
cd web && npm ci && npm run dev
```

### WASM Compiler Parity Tests

After running `./scripts/build-web.sh`, run the 12-check Node parity suite against the built `web/dist/manifest.json` and `glui-compiler-wasm`:

```sh
node web/tests/compiler-parity.mjs
```

This verifies compilation of catalog examples (`counter`, `studio`, `gallery`, `assets`), multi-module incremental edits and file deletions, `priv/` asset updates, permission diagnostics, deep widget nesting on the 8 MiB WASM stack, UTF-16 span accuracy with CRLF/emoji/CJK, and repeated `ArrayBuffer` transfers.

## Curated Catalog (`web/examples.json`)

15 browser-compatible entries are published in [`web/examples.json`](../web/examples.json):

- **Core UI**: `starter`, `counter`, `assets`, `locale`, `recovery`, `standard`, `language`
- **Rich Interactions**: `grid`, `kanban`, `design`, `studio`, `gallery`
- **Temporary Storage**: `notepad`, `files`, `markdown`

Desktop-only examples that rely on raw TCP/HTTP networking, bundled SQLite, native menus/tray/shortcuts, or local filesystem tracing (`api`, `database`, `desktop`, `devtools`, `todos`)—plus the native `corners` demo—are not listed in `web/examples.json`.

## Web Capability Boundaries

Because browser tabs cannot provide arbitrary native desktop services, [`crates/runtime-web/src/effects.rs`](../crates/runtime-web/src/effects.rs) exposes a narrow `WebCapabilities` surface:

| Capability / Effect | Web Runtime Behavior |
| --- | --- |
| Pure compute (`effect.markdown`) | Allowed |
| `filesystem` (`MemoryStorage`) | Volatile in-memory filesystem & KV store when `memory_files` is enabled (**4 MiB** total quota, **8,192** entries max, **2,048** entries/directory); otherwise `Error::PermissionDenied`. Preserved across Playground hot reloads only when package `namespace` is unchanged. |
| `write_clipboard` | Allowed via `navigator.clipboard.writeText` in secure contexts when `clipboard_write` is enabled; otherwise `Error::PermissionDenied`. |
| `read_clipboard`, `network` (HTTP/SSE/transfers), `subscription.file` | Rejected with `Error::PermissionDenied` |
| `database`, `notifications`, `file_picker`, `open_links`, `sidecar` | Rejected with `Error::Platform("<capability> unavailable on the web")` |
| `host` (`effect.host`, `effect.host_bytes`, `subscription.host`, `glui.surface`) | Returns `Error::PermissionDenied` if `"host"` (or matching `"host:<namespace>"`) is not granted. Authorized host commands and streams return `Error::Platform("host unavailable on the web")`. Custom Rust/WASM embedders can pass a [`SurfaceCatalog`](../crates/runtime-core/src/surface.rs) via `WebHost::configured(bytes, viewport, mac, preferences, catalog)` to mount portable `HostedSurface`s on `<canvas>`. |

## Font Subsetting & Notices

[`web/showcase.py`](../web/showcase.py) subsets four system fonts (`latin`, `mono`, `cjk-demo` subset to characters used in example sources, and `rtl` Arabic) into `web/generated/fonts/` and copies their third-party license notices (`ttf-dejavu.txt`, `noto-fonts.txt`, `noto-fonts-cjk.txt`) alongside them into `web/dist/fonts/`. Keep those notices intact whenever redistributing a built showcase.
