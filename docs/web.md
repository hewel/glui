# Web Showcase & Playground

Glui's portable `glui-runtime-core` and `glui-vm` crates also compile to WebAssembly so the same Gleam applications can run in a browser—both as a precompiled static **Web Showcase** and as an interactive multi-file **Playground** that compiles Gleam to `GLUI v8` bytecode inside a Web Worker. *(Note: this `web/` target is separate from `site/`, which hosts Glui's Lustre documentation website.)*

## Architecture

| Component | Path | Role |
| --- | --- | --- |
| Web Runtime | [`crates/runtime-web/`](../crates/runtime-web/) | `glui-runtime-web` (`WebApp`, `WebHost`, `WebEffects`, `MemoryStorage`): runs `.glui` packages on an HTML `<canvas>` using `anyrender_vello_cpu` (`ImageData`), DOM pointer/keyboard/IME input, `requestAnimationFrame` scheduling, and browser media preferences (`prefers-color-scheme`, `prefers-reduced-motion`, `prefers-contrast`, `navigator.language`). |
| WASM Compiler | [`compiler/wasm/`](../compiler/wasm/) | `glui-compiler-wasm` (`GluiCompiler`): wraps in-memory `DependencySnapshot` + `CompileSession` so Gleam sources and `priv/` assets compile to owned `Uint8Array` `GLUI v8` bytes with UTF-16 `DiagnosticSpan`s. Built with an 8 MiB WASM stack (`-zstack-size=8388608`). |
| Web Frontend | [`web/`](../web/) | Vite + TypeScript frontend (`web/src/`): hash-routed showcase shell, theme/locale/reduced-motion controls, CodeMirror 6 multi-file editor, lazy Web Worker compiler client (300 ms debounce, 15 s watchdog with retry), and live `replacePackage` hot-reload. |
| Showcase Packager | [`web/showcase.py`](../web/showcase.py) | Compiles curated examples from [`web/examples.json`](../web/examples.json), bundles sources and `priv/` assets with content hashes, subsets system fonts (`pyftsubset`) with license notices, and emits `web/generated/manifest.json`. |

## Prerequisites

Building the full Web Showcase & Playground locally requires:

- Rust + Cargo with the `wasm32-unknown-unknown` target
- `wasm-pack`
- Node.js & `npm`
- Python 3 with `fontTools` (`pyftsubset`)
- System fonts installed under `/usr/share/fonts/` (or `GLUI_FONT_DIR`) with corresponding license files (both Arch `/usr/share/fonts/{TTF,noto,noto-cjk}` + `/usr/share/licenses/` and Debian/Ubuntu `/usr/share/fonts/{truetype,opentype}` + `/usr/share/doc/fonts-*/copyright` layouts are detected automatically)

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

This verifies compilation of catalog examples (`counter`, `showcase`, `data`), multi-module incremental edits and file deletions, `priv/` asset updates, permission diagnostics, deep widget nesting on the 8 MiB WASM stack, UTF-16 span accuracy with CRLF/emoji/CJK, and repeated `ArrayBuffer` transfers.

## Deploying to Cloudflare Pages

Because building `web/dist/` compiles two Rust WASM crates (`glui-runtime-web` and `glui-compiler-wasm`), compiles Gleam showcase packages, and subsets system CJK/Arabic fonts with `fontTools`, build `web/dist/` on Linux CI (or locally) and upload the static output to Cloudflare Pages rather than running the build inside Cloudflare's default Pages container.

[`web/_headers`](../web/_headers) is copied into `web/generated/_headers` by `web/showcase.py` (and emitted into `web/dist/_headers` by Vite) so content-hashed bundles (`assets/`, `artifacts/`, `sources/`, `fonts/`, `compiler/`, `priv/`) are cached immutably while `manifest.json` revalidates on each deploy.

### Option A: Automated deploy via GitHub Actions (Recommended)

[`.github/workflows/deploy-web.yml`](../.github/workflows/deploy-web.yml) runs on `v*` release tags and manual `workflow_dispatch`, builds `web/dist/`, verifies it with `node web/tests/compiler-parity.mjs`, and deploys via `wrangler pages deploy`.

1. Create a Cloudflare Pages project (Direct Upload mode) in your Cloudflare dashboard.
2. In your GitHub repository (**Settings → Secrets and variables → Actions**), add:
   - **Variable** `CLOUDFLARE_PAGES_PROJECT`: your Cloudflare Pages project name
   - **Secret** `CLOUDFLARE_API_TOKEN`: API token with *Cloudflare Pages → Edit* permission
   - **Secret** `CLOUDFLARE_ACCOUNT_ID`: your Cloudflare account ID
3. Push a `v*` tag or trigger **Deploy Web** manually from the Actions tab.

### Option B: Manual local deploy with Wrangler

```sh
./scripts/build-web.sh
node web/tests/compiler-parity.mjs
npx wrangler pages deploy web/dist --project-name <your-pages-project> --branch main
```

## Curated Catalog (`web/examples.json`)

8 browser-compatible entries are published in [`web/examples.json`](../web/examples.json):

- **Core UI**: `starter`, `showcase`, `counter`
- **Temporary Storage**: `todos`, `editor`
- **Rich Interactions**: `data`, `kanban`, `canvas`

Desktop-only examples that rely on native menus, tray, or global shortcuts (`desktop`) and the standalone `motion*` animation fixtures (`motion`, `motion_flip`, `motion_layout`, `motion_overlays`) are in `examples/src/` and not listed in `web/examples.json`.

## Web Capability Boundaries

Because browser tabs cannot provide arbitrary native desktop services, [`crates/runtime-web/src/effects.rs`](../crates/runtime-web/src/effects.rs) exposes a narrow `WebCapabilities` surface:

| Capability / Effect | Web Runtime Behavior |
| --- | --- |
| Pure compute (`effect.markdown`) | Allowed |
| `filesystem` (`MemoryStorage`) | Volatile in-memory filesystem & KV store when `memory_files` is enabled (**4 MiB** total quota, **8,192** entries max, **2,048** entries/directory); otherwise `Error::PermissionDenied`. Preserved across Playground hot reloads only when package `namespace` is unchanged. |
| `write_clipboard` | Allowed via `navigator.clipboard.writeText` in secure contexts when `clipboard_write` is enabled; otherwise `Error::PermissionDenied`. |
| `read_clipboard`, `network` (HTTP/SSE/transfers), `subscription.file` | Rejected with `Error::PermissionDenied` |
| `database`, `notifications`, `file_picker`, `open_links`, `sidecar` | Rejected with `Error::Platform("<capability> unavailable on the web")` |
| `host` (`effect.host`, `effect.host_bytes`, `subscription.host`, `glui.surface`) | Requires `"host"` and, when namespaced grants are used, a matching `"host:<namespace>"`. Unauthorized commands and streams return `Error::PermissionDenied`. Authorized host commands and streams return `Error::Platform("host unavailable on the web")`. Custom Rust/WASM embedders can pass a [`SurfaceCatalog`](../crates/runtime-core/src/surface.rs) via `WebHost::configured(bytes, viewport, mac, preferences, catalog)` to mount portable `HostedSurface`s on `<canvas>`. |

## Font Subsetting & Notices

[`web/showcase.py`](../web/showcase.py) subsets four system fonts (`latin`, `mono`, `cjk-demo` subset to characters used in example sources, and `rtl` Arabic) into `web/generated/fonts/` and copies their third-party license notices (`ttf-dejavu.txt`, `noto-fonts.txt`, `noto-fonts-cjk.txt`) alongside them into `web/dist/fonts/`. Keep those notices intact whenever redistributing a built showcase.
