# Getting Started

Install Glui, scaffold a working native desktop application in Gleam, run it with live hot reload, execute its headless `.smoke` test, and package a standalone executable.

## Prerequisites

Choose the installation path that fits your platform:

- **Precompiled SDK (Linux `x86_64`)**: No Rust, Cargo, Erlang, or Node.js required. You only need `curl` (or `wget`), `tar`, `sha256sum` (or `shasum`), common system fonts, and network access on the first build to fetch `gleam_stdlib`.
- **Build from Source (Linux, macOS, Windows)**:
  - Rust and Cargo (Rust 2024 edition) with a native C toolchain
  - POSIX shell utilities (`curl`, `tar`, `patch`, `sha256sum`/`shasum`; on Windows, use Git Bash and `git config core.autocrlf false`)
  - Network access on first run to fetch the pinned upstream Gleam `1.19.2` source tarball and `gleam_stdlib`
  - **Linux**: `pkg-config`, `libxkbcommon-dev`, `libwayland-dev`, `libdbus-1-dev`, `libfontconfig1-dev`, and common system fonts
  - **macOS**: Xcode Command Line Tools (`codesign`, `ditto`)
  - **Windows**: MSVC Rust toolchain (and optionally Inno Setup 6.4+ for `.exe` installers)

## 1. Install Glui

### Option A: Precompiled SDK (Linux `x86_64`)

```sh
curl -fsSL https://github.com/hewel/glui/releases/download/v0.3.0-rc.1/install.sh | sh -s -- --version v0.3.0-rc.1
# Restart your shell (or run the printed source command), then verify:
glui --version
```

The installer automatically adds Glui's `bin` directory to your shell profile (`bash`, `zsh`, `fish`, `sh`/`dash`/`ash`, `ksh`, `csh`/`tcsh`, `nu`; pass `--no-modify-path` to skip). Once your shell reloads, `glui --version` prints `glui 0.3.0`.

### Option B: Build from Source (Linux, macOS, Windows)

```sh
git clone https://github.com/hewel/glui.git
cd glui
./glui run --entry showcase
```

On the first run, `./glui` automatically downloads and patches Gleam `1.19.2`, builds the `gluic` compiler and native `glui` runtime, and launches the interactive component showcase.

If you want a globally installed `glui` command built from source, stage and install your own SDK:

```sh
./glui sdk ./glui-sdk
./glui-sdk/glui toolchain install ./glui-sdk
export PATH="${GLUI_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/glui}/bin:$PATH"
```

## 2. Create Your First Project

Scaffold a standalone project from `templates/starter/`:

```sh
glui new my_app
cd my_app
```

*(If running from a source checkout without installing the SDK, use `./glui new my_app` and invoke `../glui` from inside `my_app`.)*

`glui new` creates:

```text
my_app/
├── .gitignore
├── gleam.toml         # Declares gleam_stdlib, glui, and (in SDK installs) glui_shadcn
├── src/
│   └── main.gleam     # Starter Elm-style counter app
└── test/
    └── main.smoke     # Headless smoke test covering clicks, time-travel, and inspector keys
```

## 3. Run with Live Hot Reload

Start the development window:

```sh
glui dev
```

*(You can also run `glui preview`, which is an alias for `glui dev`.)*

`glui dev` watches `gleam.toml`, `manifest.toml`, `src/`, `priv/`, and local path dependencies. Saving `src/main.gleam` incrementally recompiles changed modules and **preserves your current `Model` state** whenever the model schema is unchanged, contains no closures, and has no pending effects.

While the window is open, press **`F12`** to toggle the built-in scene inspector, **`F7`** to highlight dirty reactive bindings and CPU damage regions, or **`F10` / `F9` / `F8`** to step through 64-frame time-travel history.

## 4. Understand & Edit `src/main.gleam`

Glui uses the Elm Model–View–Update (MVU) architecture with compile-time reactivity. Every entry module exports `Model`, `Msg`, `init`, `update`, and `view` (plus an optional `window` tuple and `permissions` manifest):

```gleam
import gleam/int
import glui
import glui/style as s

pub const window = #("Glui · Counter", 420, 300)

pub type Model {
  Model(count: Int)
}

pub type Msg {
  Decrement
  Increment
  Reset
}

pub fn init() -> Model {
  Model(0)
}

pub fn update(model: Model, message: Msg) -> Model {
  case message {
    Decrement -> Model(model.count - 1)
    Increment -> Model(model.count + 1)
    Reset -> init()
  }
}

pub fn view(model: Model) -> glui.Node(Msg) {
  glui.column([
    glui.text("Counter")
      |> glui.style([s.text_px(18), s.text_color(0xc3c6cf)]),
    glui.text(int.to_string(model.count))
      |> glui.style([s.text_px(80), s.text_color(0xe2e2e9), s.h(26)]),
    glui.row([
      action("-1", Decrement, 0x3c4759),
      action("Reset", Reset, 0x3c4759),
      action("+1", Increment, 0x235c50),
    ])
      |> glui.style([s.gap(3)]),
  ])
  |> glui.style([s.p(6), s.gap(5), s.bg(0x111318)])
}

fn action(label: String, msg: Msg, bg: Int) -> glui.Node(Msg) {
  glui.button(label)
  |> glui.on_click(msg)
  |> glui.style([
    s.w(25),
    s.h(12),
    s.rounded_px(16),
    s.text_px(16),
    s.text_color(0xffffff),
    s.bg(bg),
    s.hover([s.bg(0x515f75)]),
  ])
}
```

Key conventions:

- **No signals or dependency arrays**: `gluic` statically determines that only the `int.to_string(model.count)` text node reads `model.count`; buttons and static layout stay untouched on clicks. See [Compile-Time Reactivity](reactivity.md).
- **Spacing & sizing**: Grid utilities (`s.p(6)`, `s.gap(3)`, `s.w(25)`) use 4 logical pixels per unit; `*_px` utilities (`s.text_px(18)`, `s.rounded_px(16)`) take exact logical pixels.
- **Ready-made styled widgets**: Projects created with the installed SDK already include `glui_shadcn` (45 accessible widgets with light/dark/high-contrast themes and built-in transitions). Import `glui_shadcn/button` to swap custom buttons for `button.button("Increment", Increment)`. See [Components](components.md).
- **Type-check & editor LSP**: Run `glui check` for fast compiler validation without launching a window, or configure your editor with `glui lsp`.

## 5. Run Headless Tests

Glui ships a built-in headless test runner that executes `test/**/*.smoke` without opening a desktop window:

```sh
glui test
```

The generated `test/main.smoke` clicks buttons, asserts visible text (`see 1`, `see 0`), verifies pixel changes (`changed`, `initial`), and exercises time-travel (`rewind`, `resume`) and inspector shortcuts (`debug F12`).

To export a PNG screenshot headlessly for visual inspection:

```sh
glui snapshot preview.png
```

See [Testing, Debugging & Performance](testing-and-debugging.md) for AccessKit semantic assertions (`a11y`), scroll/selection checks, and profiling.

## 6. Package a Standalone Executable

Bundle your compiled `GLUI v8` bytecode and any `priv/` assets directly into a single native binary:

```sh
glui package
./build/native/dist/main
```

*(On Windows, the output is `build/native/dist/main.exe`.)*

To create native OS installers (`--format deb`, `rpm`, `appimage`, `app`, or `exe`) or sign artifacts (`--sign`), see [Build, Install & Distribute](distribution.md).

## Next Steps

| Topic | Read |
| --- | --- |
| Build accessible controls with `glui/headless/*`, `glui_shadcn`, and declarative motion | [Components](components.md) |
| Understand static templates, `Derived` slots, `Branch`/`Keyed`, and `glui dump` | [Compile-Time Reactivity](reactivity.md) |
| Add files, SQLite, HTTP/SSE, menus, tray, or Rust `HostedSurface` extensions | [Effects, Permissions & Extensions](effects-and-security.md) |
| Generate typed translations from Fluent `.ftl` catalogs with RTL support | [Internationalization (i18n)](i18n.md) |
| Debug with `F12`, IPC inspector, `.smoke` tests, and `GLUI_PERF` | [Testing, Debugging & Performance](testing-and-debugging.md) |
| Explore the compiler, workspace crates, and renderers | [Architecture](architecture.md) |
| Target the browser via WebAssembly | [Web Showcase & Playground](web.md) |
