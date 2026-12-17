# Glui

English | [简体中文](README.zh-CN.md)

Build native desktop applications in [Gleam](https://gleam.run/) with an Elm-style architecture, compile-time reactivity, and a Rust runtime.

A patched Gleam compiler (`gluic`) lowers type-checked Gleam modules directly into compact `GLUI v8` bytecode, static UI templates, and bundled assets. On desktop, the Rust runtime (`glui`) handles events, layout, text shaping, GPU/CPU rendering, accessibility, and sandboxed platform services with no browser, JavaScript engine, Erlang, or BEAM required. The same core runtime also targets WebAssembly (`glui-runtime-web`) for the browser showcase and live playground.

> **Security note:** `.glui` packages are executable programs, not a safe data-interchange format. Run only trusted builds. See [Effects, Permissions & Extensions](docs/effects-and-security.md) and [SECURITY.md](SECURITY.md).

## Highlights

- **Elm architecture with compile-time reactivity**: Write plain `init`, `update`, and `view` functions in Gleam—no runtime signals or dependency arrays. The compiler extracts templates, `Derived` values, `Branch` arms, `Keyed` rows, and cross-function model field read sets so updates re-evaluate only affected bindings ([Compile-Time Reactivity](docs/reactivity.md)).
- **Native desktop rendering & accessibility**: Direct-to-swapchain `wgpu-gui` GPU renderer by default, `vello-gpu` fallback, and damage-tracked CPU fallback, paired with AccessKit screen-reader semantics, IME support, and continuous corner curves (`corners_continuous`).
- **Capability-gated platform services**: Declare explicit `permissions` for sandboxed storage, bundled SQLite, HTTP/SSE/transfers, clipboard, notifications, file pickers, multi-window, native menus, system tray, global shortcuts, file drop, and opt-in `host` / `sidecar` extensions ([Effects, Permissions & Extensions](docs/effects-and-security.md)).
- **Typed Fluent i18n**: Generate type-safe Gleam message modules from `.ftl` catalogs with `glui i18n`, including CLDR cardinal/ordinal plurals, locale number formatting, and automatic RTL layout ([Internationalization](docs/i18n.md)).
- **Built-in developer tools**: Hot-reloading `dev` mode, live node inspector and 64-frame time-travel replay (`F12`–`F6`), local IPC inspector, headless `.smoke` tests with AccessKit and pixel assertions, and frame/stage profiling ([Testing, Debugging & Performance](docs/testing-and-debugging.md)).
- **Single-binary packaging & Web target**: Package standalone executables and native installers (`bin`, `exe`, `app`, `appimage`, `deb`, `rpm`) with optional signing ([Build, Install & Distribute](docs/distribution.md)), or compile and run in the browser via WebAssembly ([Web Showcase & Playground](docs/web.md)).

## Quick Start

### Option 1: Precompiled SDK (Linux x86_64)

Precompiled SDK releases are published on [GitHub Releases](https://github.com/hewel/glui/releases) (currently Linux `x86_64`; macOS and Windows can build from source below). Installing the SDK requires no Rust, Cargo, Erlang, or Node.js:

```sh
curl -fsSL https://github.com/hewel/glui/releases/download/v0.3.0-rc.1/install.sh | sh -s -- --version v0.3.0-rc.1
# Restart your shell (or run the printed source command), then:
glui new counter-app
cd counter-app
glui test
glui dev
```

The installer verifies `SHA256SUMS` and automatically adds Glui to `PATH` for your shell (`bash`, `zsh`, `fish`, `sh`/`dash`/`ash`, `ksh`, `csh`/`tcsh`, `nu`; pass `--no-modify-path` to skip). See [Build, Install & Distribute](docs/distribution.md) for manual verification, `--pre` / `--version` / `--force`, and offline installation.

### Option 2: Run from Source

Building from a source checkout requires Rust, Cargo, a native C/system toolchain, standard shell utilities (`curl`, `tar`, `patch`), and network access on the first run to download the pinned Gleam source tarball (`compiler/gleam.lock`) and Gleam stdlib. On Linux, also install `pkg-config`, `libxkbcommon-dev`, `libwayland-dev`, `libdbus-1-dev`, `libfontconfig1-dev`, and common system fonts.

From the repository root, `./glui` builds the patched compiler and runtime automatically and defaults to `examples/` (entry `todos`):

```sh
./glui run --entry showcase
./glui dev --entry data
./glui test --entry kanban
./glui snapshot canvas.png --entry canvas
```

To scaffold a standalone project from [templates/starter/](templates/starter/) without copying the full examples suite:

```sh
./glui new counter-app
cd counter-app
../glui dev
```

`run`, `dev`, `preview`, `bench`, and `package` default to the optimized release runtime while keeping hot reload and debugging available in `dev`. Native windows prefer `wgpu-gui` GPU rendering and fall back automatically; use `GLUI_RENDERER=cpu` to force software rendering or `GLUI_GPU=0` when building without GPU support.

## Your First Component

After running `glui new counter-app` and `glui dev`, edit `view` in `src/main.gleam` (keeping the generated `Model`, `Msg`, `init`, and `update`):

```gleam
pub fn view(model: Model) -> glui.Node(Msg) {
  glui.column([
    glui.text(int.to_string(model.count)),
    action("Increment", Increment),
    action("Decrement", Decrement),
    action("Reset", Reset),
  ])
  |> glui.style([s.gap(3), s.p(6), s.bg(0xf3f5f0)])
}

fn action(label: String, msg: Msg) -> glui.Node(Msg) {
  glui.button(label)
  |> glui.on_click(msg)
  |> glui.style([
    s.h(10),
    s.px(4),
    s.rounded_px(8),
    s.text_color(0xffffff),
    s.bg(0x235c50),
    s.hover([s.bg(0x184638)]),
  ])
}
```

- `init` returns the initial `Model`, `update(model, msg)` returns the next `Model` (or `#(Model, effect.Effect(Msg))` when running side effects), and `view(model)` describes the UI.
- Components are ordinary Gleam functions returning `glui.Node(msg)`.
- Spacing and sizing utilities use increments of 4 logical pixels (`s.p(6)` = 24px); `*_px` utilities specify exact logical pixels. `s.w_percent(100)` sizes relative to the parent width and `s.grow()` allocates remaining flex space.
- Dynamic lists use `glui.keyed_list` / `glui.keyed_list_by` with stable sibling-unique keys.
- Saving a file in `dev` recompiles changed modules and preserves model state when the model schema is unchanged, contains no closures, and has no pending effects; otherwise the app re-initializes cleanly.
- Use `glui check` for type + native-backend validation, `glui lsp` for editor integration, `glui diagnostics` for structured JSON diagnostics (0-based line and UTF-16 column), and `glui preview` as an alias for `dev`.

To see exactly which bindings re-evaluate when `model.count` changes, read [Compile-Time Reactivity](docs/reactivity.md).

## Examples

Run any of the 12 [examples](examples/src/) with `./glui run --entry <name>` or run all [smoke tests](examples/test/) with `./glui test`.

| Entry | What to try |
| --- | --- |
| `showcase` | Explore `glui_shadcn` components in light, dark and high-contrast themes. Press `Ctrl+K` to jump to a section. |
| `counter` | Learn Elm’s Model–View–Update (MVU) loop with a minimal counter. |
| `todos` *(default)* | Manage tasks with local persistence and reactive keyed lists. |
| `editor` | Edit Markdown notes in a split pane, switch themes and protect unsaved changes with `prevent_close`. |
| `data` | Explore 100,000 rows with a virtualized DataGrid, Table, List and Tree. |
| `kanban` | Drag tasks between columns and resize the board’s panes. |
| `canvas` | Compare spring and tween animations on an interactive vector canvas. |
| `desktop` | Try native OS menus, the system tray, global shortcuts, clipboard, file picker and notifications. |
| `motion`, `motion_flip`, `motion_layout`, `motion_overlays` | Inspect declarative transitions, keyed FLIP reordering, collapse/reveal layout motion, and exit-animated overlays. |

The [Web Showcase & Playground](docs/web.md) includes the seven browser-compatible core examples plus `starter` in place of the native-only `desktop` and standalone `motion*` fixtures.

## SDK Modules

The SDK has three layers in two packages. [Core](packages/glui/src/) provides nodes and utilities. Its [headless primitives](packages/glui/src/glui/headless/) (26 modules) add keyboard, focus, and accessibility behavior without styling. The optional [glui_shadcn](packages/glui_shadcn/src/glui_shadcn/) package builds 45 accessible widget modules (plus `layout`, `markdown`, `theme`, `tokens`, and `typography`) on that behavior, with semantic tokens, theme presets, ADT variants, typed slot styles, and built-in transitions.

| Area | Modules |
| --- | --- |
| Core & Styling | [`glui`](packages/glui/src/glui.gleam) · [`glui/style`](packages/glui/src/glui/style.gleam) · [`glui/theme`](packages/glui/src/glui/theme.gleam) |
| Placement, virtualization & parsing | `glui/anchor` · `glui/data` (viewport and paging math) · `glui/markdown` (CommonMark parser) |
| Form data | `glui/validation` · `glui/rows` · `glui/date` · `glui/time` · `glui/color` |
| Headless foundations (`glui/headless/`) | `part`, `collection`, `navigation`, `typeahead`, `disclosure`, `presence`, `layer`, `ui` |
| Headless controls | `checkbox`, `switch`, `toggle`, `collapsible`, `radio_group`, `tabs`, `toggle_group`, `slider`, `accordion` |
| Headless layers & choices | `tooltip`, `popover`, `dialog`, `toast`, `select`, `menu`, `menubar`, `combobox`, `command` |
| Styled presets (`glui_shadcn/`) | `tokens`, `theme`, `button`, `field`, `select`, `dropdown_menu`, `date_picker`, `data_grid`, `markdown`, and more |
| Media, Graphics & Rich Text | [`glui/assets`](packages/glui/src/glui/assets.gleam) · [`glui/canvas`](packages/glui/src/glui/canvas.gleam) · [`glui/gestures`](packages/glui/src/glui/gestures.gleam) · [`glui/motion`](packages/glui/src/glui/motion.gleam) |
| Effects, Platform & Utilities | [`glui/effect`](packages/glui/src/glui/effect.gleam) · [`glui/subscription`](packages/glui/src/glui/subscription.gleam) · [`glui/native`](packages/glui/src/glui/native.gleam) · [`glui/window`](packages/glui/src/glui/window.gleam) · [`glui/i18n`](packages/glui/src/glui/i18n.gleam) · [`glui/json`](packages/glui/src/glui/json.gleam) · [`glui/iterator`](packages/glui/src/glui/iterator.gleam) |

## Documentation

| Guide | Covers |
| --- | --- |
| [Getting Started](docs/getting-started.md) | Install the SDK or build from source, scaffold `glui new`, run `dev` hot reload, `.smoke` tests, and package a native binary |
| [Architecture](docs/architecture.md) | Compilation pipeline (`GLUI v8`), workspace crates, compiler patch, local verification & upstream Gleam upgrades |
| [Components](docs/components.md) | Package setup, state ownership, custom visuals, keyed rows, and migration |
| [Compile-Time Reactivity](docs/reactivity.md) | Templates, `SubTemplate`, `Derived` slots, `Branch`/`Keyed`, read summaries, runtime scheduling, and `glui dump` |
| [Effects, Permissions & Extensions](docs/effects-and-security.md) | Effects & subscriptions, capabilities & `"host:<namespace>"`, sandbox storage, `HostRegistry` commands/streams, `HostedSurface` (`glui.surface`), `sidecar`, and custom runtime modules |
| [Internationalization (i18n)](docs/i18n.md) | `glui i18n` Fluent (`.ftl`) codegen, CLDR pluralization, number formatting, and RTL support |
| [Testing, Debugging & Performance](docs/testing-and-debugging.md) | Inspector hotkeys, time-travel, snapshot export, IPC inspector, `.smoke` tests, rendering backends, `GLUI_PERF`, and env vars |
| [Web Showcase & Playground](docs/web.md) | `glui-runtime-web`, WASM compiler worker, CodeMirror 6 playground, parity tests, and web capability limits |
| [Build, Install & Distribute](docs/distribution.md) | Precompiled SDK installation, `glui toolchain`, OS installers (`bin`/`exe`/`app`/`appimage`/`deb`/`rpm`), signing, and Hex export |

## Contributing, Security & License

- **Contributing**: See [CONTRIBUTING.md](CONTRIBUTING.md) for development prerequisites, test suites, and pull request guidelines.
- **Security**: See [SECURITY.md](SECURITY.md) for Glui's trust boundaries and how to report vulnerabilities privately.
- **License**: Licensed under the [Apache License, Version 2.0](LICENSE). The patched `gluic` compiler is built from upstream [Gleam](https://github.com/gleam-lang/gleam) (also Apache-2.0), whose license notice is included in staged SDK distributions.
