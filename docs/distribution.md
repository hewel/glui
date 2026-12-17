# Build, install, and distribute Glui apps

## Install a precompiled SDK

Precompiled Linux `x86_64` SDK archives (`glui-<version>-linux-x86_64.tar.gz` + `SHA256SUMS`) are published on [GitHub Releases](https://github.com/hewel/glui/releases) whenever a `v*` tag is pushed (via `.github/workflows/release.yml`). The `glui` and `gluic` executables in the archive already contain the native runtime and patched compiler (`GLUI v8`); installing them does not use Cargo, Rust, Erlang, or Node.js.

### One-line installer (Linux x86_64)

```sh
curl -fsSL https://github.com/hewel/glui/releases/download/v0.3.0-rc.1/install.sh | sh -s -- --version v0.3.0-rc.1
# Restart your shell (or run the printed source command), then:
glui new counter-app
glui test --project counter-app
glui dev --project counter-app
```

[`scripts/install.sh`](https://github.com/hewel/glui/blob/main/scripts/install.sh) resolves the latest stable GitHub Release (or latest prerelease via `--pre` / `GLUI_PRERELEASE=1`, or a specific version via `--version 0.3.0` / `GLUI_VERSION`), downloads using `curl` or `wget`, verifies the archive against `SHA256SUMS`, installs it with `glui toolchain install`, activates the installed version (pass `--no-activate` to keep the current version active, or `--force` to reinstall an existing version), and automatically configures `PATH` for detected and existing shells (`bash`, `zsh`, `fish`, `sh`/`dash`/`ash`, `ksh`, `csh`/`tcsh`, `nu`; pass `--no-modify-path` or `GLUI_NO_MODIFY_PATH=1` to skip). For offline installs, pass `--archive <tarball> --checksums <SHA256SUMS>`.

### Manual archive install

Download the SDK archive and `SHA256SUMS` from [GitHub Releases](https://github.com/hewel/glui/releases) (macOS and Windows users can stage a local SDK from source via `./glui sdk ./glui-sdk`), verify the SHA-256 digest, extract `glui-sdk/`, and install it directly:

On Linux or macOS, from the directory containing the extracted SDK:

```sh
sha256sum -c SHA256SUMS
tar -xzf glui-<version>-linux-x86_64.tar.gz
./glui-sdk/glui toolchain install ./glui-sdk
export PATH="${GLUI_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/glui}/bin:$PATH"
glui new counter-app
glui test --project counter-app
glui dev --project counter-app
```

On Windows in PowerShell:

```powershell
.\glui-sdk\glui.exe toolchain install .\glui-sdk
$SdkHome = if ($env:GLUI_HOME) { $env:GLUI_HOME } else { Join-Path $env:LOCALAPPDATA Glui }
$env:Path = "$(Join-Path $SdkHome bin);$env:Path"
glui new counter-app
glui test --project counter-app
glui dev --project counter-app
```

### Cutting a GitHub Release

Keep `Cargo.toml` (`[workspace.package].version`) and `packages/glui/gleam.toml` (`packages/glui_shadcn/gleam.toml`) on the same `MAJOR.MINOR.PATCH` version, then push a matching tag:

```sh
git tag v0.3.0
git push origin v0.3.0
```

`.github/workflows/release.yml` verifies that the tag matches `sdk-version`, runs the workspace test suite, validates the installed SDK and Linux packagers (`bin`, `deb`, `rpm`, `appimage`), tests `scripts/install.sh` against the archive, and publishes `glui-<version>-linux-x86_64.tar.gz`, `SHA256SUMS`, and `install.sh` to GitHub Releases. Tags containing a hyphen (such as `v0.3.0-rc.1`) are marked as prereleases.

The first native build may fetch the pinned `gleam_stdlib` package from Hex; project dependencies resolve normally. The SDK bundles both the `glui` and `glui_shadcn` source packages. `glui new` points the project at those local versions so APIs do not silently change when switching tools. If removing an SDK version, update any project dependencies that still refer to its `packages/glui` or `packages/glui_shadcn` directories.

Install another archive with `glui toolchain install DIRECTORY`. `toolchain list` marks the active SDK, `toolchain use VERSION` switches it, `toolchain current` prints it, and `toolchain remove VERSION` removes an inactive version. Archives stay side-by-side under `GLUI_HOME`; installing does not replace an active version. To create an SDK from source on the target OS and CPU, run `./glui sdk DIRECTORY` in the checkout. Use Git Bash for the source scripts on Windows.

## Build and inspect an app

The default module is `main`; use `--entry module/name` for a different entry. Both the checkout and the SDK create projects from `templates/starter/`.

In a source checkout, `./glui` uses the project in the current directory or falls back to `examples/` (default entry `todos`, except `test` which runs all scenarios). Run `./glui test --project examples` for all scenarios. Example bytecode goes to the checkout's `build/` instead of `build/native/`. `scripts/build.sh` builds the patched compiler and the `glui` binary from `crates/runtime/`; `./glui check --entry showcase` needs only the compiler.

```sh
glui check --project counter-app
glui build --project counter-app
glui inspect --project counter-app
glui snapshot counter.png --project counter-app
glui bench --project counter-app
glui diagnostics --project counter-app
glui i18n --input locales --output src/messages.gleam --default en --check
```

`preview` is an alias for `dev` on the selected entry. `glui lsp` launches the SDK's Gleam language server for your editor; run it with the project's working directory. `glui i18n` generates a typed Gleam message module from Fluent (`.ftl`) catalogs (`--check` fails if the file is missing or out of date). `test` runs `test/**/*.smoke` in path order, or just the matching scenario when given `--entry`. `diagnostics` emits compiler diagnostics on stderr on a failed build and a JSON package report on stdout on success. The installed SDK uses optimized precompiled tools (and accepts `--release` as a no-op). In a checkout, `run`, `dev`, `preview`, `bench`, and `package` also use the optimized runtime without `--release`.

For automation, set `GLUI_DIAGNOSTICS_OUTPUT` and `GLUI_PERF_OUTPUT` to separate absolute paths. Native compiler diagnostics (`source: "glui"`) and enabled runtime telemetry (`type` identifies the event) append as NDJSON with `schema_version: 1` instead of mixing with human stderr. `GLUI_SLOT_TRACE` has its own destination; each `slot_trace` record carries `schema_version: 1`, `type: "slot_trace"` and a `session` ID for grouping turns across windows. See [Testing, Debugging & Performance](https://github.com/hewel/glui/blob/main/docs/testing-and-debugging.md#machine-readable-streams).

The `diagnostics` and `bench` stdout reports also include `schema_version: 1`. The package `format` remains `6`; `bench` reports the same CPU timing as both `cpu_present_us` and `present_us`.

Native windows prefer the direct-to-swapchain `wgpu-gui` hardware GPU backend, fall back to `vello-gpu`, and fall back to software (`cpu`) if GPU initialization fails. Set `GLUI_RENDERER=vello` to select `vello-gpu`, `GLUI_RENDERER=cpu` to force software rendering, or `GLUI_GPU=0` when building from source to omit GPU support from the runtime or SDK. To measure interactive performance, set `GLUI_PERF=1` (readable), `GLUI_PERF=json` (JSON lines on stderr), or `GLUI_PERF=frames` (per-frame JSON), interact with a window, then close it normally. Every 120 presentations, `frame_ms` measures frame preparation through renderer return and `input_ms` starts with the first redraw-triggering input, including retries. Neither measures monitor scanout. JSON times are in microseconds.

At backend change or close, the steady summary excludes the first presentation and reports nearest-rank P50/P95/P99 and maximum for the latest 2,048 presentations. Stage and work figures are per-frame P50/P95. Update includes input work before redraw; update and layout breakdowns are nested, not extra frame time. Created rows count renderer evaluations, reused rows count retained ranges. Skips, time spent in skipped attempts (excluding retry delays), device losses and CPU fallbacks cover the entire backend session. `bench` reports CPU-only offscreen timings after warmup, with per-stage and work medians; `present_us` is rasterization and output, not display latency.

On supported Vulkan devices, the `vello-gpu` backend reuses compiled pipelines across launches in `glui/pipelines` under the user cache directory (`$XDG_CACHE_HOME` or `~/.cache` on Linux, `%LOCALAPPDATA%` on Windows). This cache is disposable. Missing, invalid or unwritable cache files do not disable GPU rendering. `GLUI_PERF=1` reports bytes loaded and pipeline initialization time; the driver decides whether it can reuse the data.

Store application assets in `priv/`. Use paths relative to that directory, with `/` between segments, for example `asset:images/logo.png`. Symbolic links are not supported. `build` writes raw `GLUI v8` bytecode under `build/native/`. `package` embeds that bytecode and its assets in the native executable; there is no runtime `priv/` directory or `.glui` sidecar. The executable also accepts `--inspect`, `--snapshot FILE`, `--bench`, `--diagnostics`, `--dump`, `--smoke [SCENARIO]`, and `--inspector-socket PATH --inspector-token-file PATH` directly.

Keep the compiler (`gluic`), runtime (`glui`), and `glui` Gleam package on the same release version, and rebuild `.glui` packages after upgrading.

## Produce installers locally

Build on the target OS and CPU. `glui package --project counter-app` produces a single executable under `build/native/dist/`; `--output PATH` chooses a destination. The examples built from the checkout still use `build/dist/`. Installers use the project's stable `MAJOR.MINOR.PATCH` version from `gleam.toml`.

| `--format` | Host | Tool and output |
| --- | --- | --- |
| `bin` (default) | All | Standalone executable, with `.exe` on Windows |
| `exe` | Windows | Inno Setup 6.4+ (`ISCC.exe` or `GLUI_ISCC`), per-user installer with Start menu shortcut and uninstaller |
| `app` | macOS | `.app` bundle, sealed with system `codesign`; zip with `ditto -c -k --keepParent` to transport the bundle |
| `appimage` | Linux | AppImage via appimagetool (`GLUI_APPIMAGETOOL` may specify its path) |
| `deb` | Linux | Debian package via `dpkg-deb` |
| `rpm` | Linux | RPM package via `rpmbuild` |

For example, `glui package --project counter-app --format exe --output counter-setup.exe` creates a real Windows setup program. Linux artifacts use the target system's libraries and are not cross-compiled. Build on a system compatible with your oldest supported Linux distribution. The macOS executable reserves space for the bytecode inside a signed Mach-O section; despite the trailing zero space in the unsigned runtime template, the shipped `.app` can be compressed normally. The bytecode size limit, including assets, is 64 MiB plus its format header.

`--sign IDENTITY` opts into real signing using credentials already on the build machine:

- Windows: select a certificate in the system store with its 40-digit thumbprint. The SDK uses SignTool (`GLUI_SIGNTOOL`) on the application and the installer, and verifies the signatures. Optional `GLUI_TIMESTAMP_URL` is the RFC 3161 timestamp server.
- macOS: pass the Keychain identity, such as your Developer ID Application identity. The SDK uses `codesign` with hardened runtime and secure timestamp, then verifies the seal. Without an identity, the output is ad-hoc signed and not ready for Gatekeeper public distribution. Notarization is separate and is not invoked.
- Linux: pass a GPG key fingerprint. The SDK produces and verifies a detached armored `.asc` signature. Recipients use `gpg --verify FILE.asc FILE` with a trusted public key.

## Prepare the Gleam package for Hex

`packages/glui/gleam.toml` pins the supported Gleam and stdlib versions and declares the package description and `Apache-2.0` license. The package is for the native SDK; its native operations are not an Erlang or JavaScript runtime implementation. To export a local Hex tarball using the repository license:

```sh
glui hex-tarball --license Apache-2.0 \
  --license-file LICENSE --output glui.tar
```

The command invokes `gleam export hex-tarball` in a temporary copy with the supplied license metadata. It uses the normal Gleam Hex-export toolchain (including Erlang for an Erlang-target export). It neither changes the checked-in metadata nor contacts a publication endpoint. Reserving a package name, releasing, and publishing are separate maintainer actions. CI produces local artifacts and uses no signing or registry credentials.
