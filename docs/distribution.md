# Build, install, and distribute Gleam UI apps

## Install a precompiled SDK

Use the SDK archive for your OS and CPU from the `native-desktop` CI artifacts. Verify the archive's SHA-256 against `SHA256SUMS` from the same trusted build and extract the archive. There is no published update feed. The `gleam-ui` and `gleamc-ui` executables in the directory already contain the native runtime and patched compiler; installing them does not use Cargo, Rust, Erlang, or Node.js.

On Linux or macOS, from the directory containing the extracted SDK:

```sh
./gleam-ui-sdk/gleam-ui toolchain install ./gleam-ui-sdk
export PATH="${GLEAM_UI_HOME:-${XDG_DATA_HOME:-$HOME/.local/share}/gleam-ui}/bin:$PATH"
gleam-ui new counter-app
gleam-ui test --project counter-app
gleam-ui dev --project counter-app
```

On Windows in PowerShell:

```powershell
.\gleam-ui-sdk\gleam-ui.exe toolchain install .\gleam-ui-sdk
$SdkHome = if ($env:GLEAM_UI_HOME) { $env:GLEAM_UI_HOME } else { Join-Path $env:LOCALAPPDATA GleamUI }
$env:Path = "$(Join-Path $SdkHome bin);$env:Path"
gleam-ui new counter-app
gleam-ui test --project counter-app
gleam-ui dev --project counter-app
```

The first native build may fetch the pinned `gleam_stdlib` package from Hex; project dependencies resolve normally. The SDK bundles the `gleam_ui` source package. `new` points the project at that local version so its API does not silently change when switching tools. If removing an SDK version, update any project dependencies that still refer to its `packages/ui` directory.

Install another archive with `gleam-ui toolchain install DIRECTORY`. `toolchain list` marks the active SDK, `toolchain use VERSION` switches it, `toolchain current` prints it, and `toolchain remove VERSION` removes an inactive version. Archives stay side-by-side under `GLEAM_UI_HOME`; installing does not replace an active version. To create an SDK from source on the target OS and CPU, run `./gleam-ui sdk DIRECTORY` in the checkout. Use Git Bash for the source scripts on Windows.

## Build and inspect an app

The default module is `main`; use `--entry module/name` for a different entry. Both the checkout and the SDK create projects from `templates/starter/`.

In a source checkout, `./gleam-ui` uses the project in the current directory or falls back to `examples/` (default entry `todos`). Run `./gleam-ui test --project examples` for all scenarios. Example bytecode goes to the checkout's `build/` instead of `build/native/`. `scripts/build.sh` builds the patched compiler and the `gleam-ui` binary from `crates/runtime/`; `./gleam-ui check --entry gallery` needs only the compiler.

```sh
gleam-ui check --project counter-app
gleam-ui build --project counter-app
gleam-ui inspect --project counter-app
gleam-ui snapshot counter.png --project counter-app
gleam-ui bench --project counter-app
gleam-ui diagnostics --project counter-app
```

`preview` is `dev` for the selected entry. `gleam-ui lsp` launches the SDK's Gleam language server for your editor; run it with the project's working directory. `test` runs `test/**/*.smoke` in path order, or just the matching scenario when given `--entry`. `diagnostics` emits compiler diagnostics on stderr on a failed build and a JSON package report on stdout on success. The installed SDK uses optimized precompiled tools. In a checkout, `run`, `dev`, `preview`, `bench`, and `package` also use the optimized runtime without `--release`.

Native windows prefer a hardware GPU and fall back to software. Set `GLEAM_UI_RENDERER=cpu` at launch to force software, or `GLEAM_UI_GPU=0` when building from source to omit GPU support from the runtime or SDK. To measure interactive performance, set `GLEAM_UI_PERF=1`, interact with a window, then close it normally. Standard error reports the renderer and per-window P50/P95 in batches of 120 frames and at backend change or close. `frame_ms` measures frame preparation through renderer return; `input_ms` starts with the first redraw-triggering input delivered for that frame. Neither measures monitor scanout. `bench` is CPU-only and offscreen.

On supported Vulkan devices, native windows reuse compiled pipelines across launches in `gleam-ui/pipelines` under the user cache directory (`$XDG_CACHE_HOME` or `~/.cache` on Linux, `%LOCALAPPDATA%` on Windows). This cache is disposable. Missing, invalid or unwritable cache files do not disable GPU rendering. `GLEAM_UI_PERF=1` reports bytes loaded and pipeline initialization time; the driver decides whether it can reuse the data.

Store application assets in `priv/`. Use paths relative to that directory, with `/` between segments, for example `asset:images/logo.png`. Symbolic links are not supported. `build` writes raw `.gui` bytecode under `build/native/`. `package` embeds that bytecode and its assets in the native executable; there is no runtime `priv/` directory or `.gui` sidecar. The executable also accepts `--inspect`, `--snapshot FILE`, `--bench`, `--diagnostics`, `--dump`, and `--smoke [SCENARIO]` directly.

## Produce installers locally

Build on the target OS and CPU. `gleam-ui package --project counter-app` produces a single executable under `build/native/dist/`; `--output PATH` chooses a destination. The examples built from the checkout still use `build/dist/`. Installers use the project's stable `MAJOR.MINOR.PATCH` version from `gleam.toml`.

| `--format` | Host | Tool and output |
| --- | --- | --- |
| `bin` (default) | All | Standalone executable, with `.exe` on Windows |
| `exe` | Windows | Inno Setup 6.4+ (`ISCC.exe` or `GLEAM_UI_ISCC`), per-user installer with Start menu shortcut and uninstaller |
| `app` | macOS | `.app` bundle, sealed with system `codesign`; zip with `ditto -c -k --keepParent` to transport the bundle |
| `appimage` | Linux | AppImage via appimagetool (`GLEAM_UI_APPIMAGETOOL` may specify its path) |
| `deb` | Linux | Debian package via `dpkg-deb` |
| `rpm` | Linux | RPM package via `rpmbuild` |

For example, `gleam-ui package --project counter-app --format exe --output counter-setup.exe` creates a real Windows setup program. Linux artifacts use the target system's libraries and are not cross-compiled. Build on a system compatible with your oldest supported Linux distribution. The macOS executable reserves space for the bytecode inside a signed Mach-O section; despite the trailing zero space in the unsigned runtime template, the shipped `.app` can be compressed normally. The bytecode size limit, including assets, is 64 MiB plus its format header.

`--sign IDENTITY` opts into real signing using credentials already on the build machine:

- Windows: select a certificate in the system store with its 40-digit thumbprint. The SDK uses SignTool (`GLEAM_UI_SIGNTOOL`) on the application and the installer, and verifies the signatures. Optional `GLEAM_UI_TIMESTAMP_URL` is the RFC 3161 timestamp server.
- macOS: pass the Keychain identity, such as your Developer ID Application identity. The SDK uses `codesign` with hardened runtime and secure timestamp, then verifies the seal. Without an identity, the output is ad-hoc signed and not ready for Gatekeeper public distribution. Notarization is separate and is not invoked.
- Linux: pass a GPG key fingerprint. The SDK produces and verifies a detached armored `.asc` signature. Recipients use `gpg --verify FILE.asc FILE` with a trusted public key.

## Prepare the Gleam package for Hex

`packages/ui/gleam.toml` pins the supported Gleam and stdlib versions and declares the package description. The package is for the native SDK; its native operations are not an Erlang or JavaScript runtime implementation. The checkout does not select a publication license. Once the owner has authorized one, use the official local Hex export with that SPDX identifier and the corresponding license text:

```sh
gleam-ui hex-tarball --license "$APPROVED_SPDX" \
  --license-file "$APPROVED_LICENSE_FILE" --output gleam_ui.tar
```

The command invokes `gleam export hex-tarball` in a temporary copy with the supplied license metadata. It uses the normal Gleam Hex-export toolchain (including Erlang for an Erlang-target export). It neither changes the checked-in metadata nor contacts a publication endpoint. Choosing a license, reserving a package name, releasing, and publishing are separate owner actions. CI produces local artifacts and uses no signing or registry credentials.
