# Effects, Permissions & Extensions

Pure Glui apps implement `init() -> Model`, `update(model, msg) -> Model`, and `view(model) -> glui.Node(Msg)`. When an app needs I/O, timers, storage, networking, native desktop integration, or custom Rust/native helpers, it uses Elm-style effects, subscriptions, and an explicit capability manifest.

## Effects and Subscriptions

See [`examples/src/editor.gleam`](../examples/src/editor.gleam), [`examples/src/todos.gleam`](../examples/src/todos.gleam), and [`examples/src/desktop.gleam`](../examples/src/desktop.gleam) for complete examples.

To run side effects, change both `init` and `update` to return `#(Model, effect.Effect(Msg))` and optionally add `pub fn subscriptions(model: Model) -> subscription.Subscription(Msg)`:

- **No-op & composition**: `effect.none()`, `effect.batch([...])`, `effect.sequence([...])`, and `effect.map`.
- **Async results**: Operations such as `effect.read_file("notes.txt", Loaded)` pass `Result(String, effect.Error)` to your `Loaded` message constructor. Guard against stale responses by comparing document IDs or revision counters in `update` so slower requests cannot overwrite newer edits.
- **Cancellation & scoping**:
  - `effect.named("save", eff)` replaces any in-flight task with the same key.
  - `effect.cancel("save")` requests cancellation. Cancellation does **not** roll back writes that already completed and cannot force-close native OS modal dialogs.
  - `effect.scope` / `effect.cancel_scope` group and cancel related work together.
- **Subscriptions**: `subscriptions(model)` declaratively describes active timers (`every`, `frame`), SSE streams (`sse`), host streams (`host`), file watchers (`file`), window/input events (`resize`, `focus`, `key`, `keys`, `close`, `theme`, `window_message`), app lifecycle events (`background`, `open`), scoped subscriptions (`scope`), and platform events (`platform`, or typed wrappers in `glui/window` and `glui/i18n`).

## Security Model & Permissions

> **Trust boundary:** `.glui` packages are compiled programs, not untrusted documents. Capability declarations restrict which runtime APIs a package may call; they are **not** an OS-level sandbox and do not replace process isolation or code signing. Only run trusted builds.

Declare capabilities in the entry module as a public list of string literals:

```gleam
pub const permissions = ["filesystem", "database"]
```

To deny every optional capability explicitly:

```gleam
pub const permissions: List(String) = []
```

If `pub const permissions` is **omitted**, the compiler applies the legacy default set `["filesystem", "network", "clipboard"]`. Unknown or duplicate permission names are rejected at compile time ([`compiler/bundle.rs`](../compiler/bundle.rs)).

### Capability Reference

| Permission | Enables |
| --- | --- |
| `"filesystem"` | Sandboxed app files/directories/KV storage (`effect.read`, `persist`, `remove`, `read_file`, `write_file`, `list_files`, etc.), `subscription.file`, and (paired with `"network"`) file `download` / `upload` |
| `"network"` | `effect.http`, `http_with_redirects`, `http_stream`, `subscription.sse`, and (paired with `"filesystem"`) `download` / `upload` |
| `"clipboard"` | `effect.read_clipboard`, `effect.write_clipboard` |
| `"database"` | Bundled per-app SQLite (`effect.db_execute`, `db_query`, `db_page`) |
| `"notifications"` | Desktop notifications (`effect.notify`) |
| `"file_picker"` | Native open/save file dialog (`effect.pick_file`) |
| `"open_links"` | Opening external URLs (`effect.open_link`) |
| `"menu"` | Native application menus (`window.set_menu`, `clear_menu`, menu events) |
| `"tray"` | System tray icons and menus (`window.set_tray`, `clear_tray`, tray events) |
| `"global-shortcut"` | System-wide hotkeys (`window.register_shortcut`, `unregister_shortcut`, shortcut events) |
| `"file_drop"` | OS file drag-and-drop events onto the window |
| `"host"` | Registered operations (`effect.host`, `effect.host_bytes`), streams (`subscription.host`), and hosted surfaces (`glui.surface`) |
| `"host:<namespace>"` | Restricts `"host"` to the listed command modules, stream sources, or surface kinds. Both the compiler and runtime require `"host"` alongside these grants. |
| `"sidecar"` | Executing trusted native helper binaries in `GLUI_SIDECAR_DIR` via `effect.sidecar` |

### Storage Partitioning

- Sandboxed files (`cap-std`) and SQLite databases are partitioned by project namespace and entry name under the platform data directory (`$XDG_DATA_HOME/glui` or `~/.local/share/glui` on Linux, `~/Library/Application Support/glui` on macOS, `%LOCALAPPDATA%\glui` on Windows).
- Set `GLUI_DATA_DIR` to point storage at an isolated directory.
- Picking or dropping a file through the OS does **not** grant arbitrary absolute-path filesystem access to the package.

## Native Extensions: `host` and `sidecar`

Both extension mechanisms require explicit permission declarations and are intended only for trusted apps. Both enforce a **10 MiB** (`glui_vm::JSON_BYTE_LIMIT`) cap on request input and response output.

### 1. Rust `HostRegistry` (`"host"`)

Embed the `glui` Rust crate and register statically linked operations on a [`glui::HostRegistry`](../crates/runtime/src/app/effects/host.rs):

```rust
let mut hosts = glui::HostRegistry::default();
hosts.register("math", "double", |input, _cancel| {
    Ok(format!("{input}{input}"))
});
glui::run(package, hosts)?;
```

- Pass `HostRegistry` to `glui::run`, `glui::run_with_options`, `glui::smoke`, or `glui::cli`.
- The standard `glui` binary registers **no** built-in host operations; unregistered `(module, operation)` pairs return `Error::NotFound`.
- `register` runs under `ExecutionPolicy::BoundedWorker` on a shared 4-worker pool (channel capacity 64) with `EndpointLimits::default()` (10 MiB request/reply, 32 in-flight, 64 MiB queued). `register_with_limits` and `register_bytes` accept custom `EndpointLimits` (up to 10 MiB request/reply, 2,048 in-flight, 64 MiB queued) and an `ExecutionPolicy`: `BoundedWorker`, `ShortCpu` for short computations only, or `Service` for serialized per-module single-worker execution. Admissions charge request/job overhead plus each endpoint's `max_reply_bytes` against the 64 MiB pending effect budget. Panics and overload return `Error::Platform`.
- Pass whole bytes to `effect.host_bytes` and `subscription.host` (non-byte-aligned `BitArray` values fail with `Error::InvalidRequest`). A `register_stream` factory receives config bytes and a `HostSender` under `MailboxLimits` (defaults: 32 items, 512 KiB queued, 256 KiB per event) and returns a nonblocking `StreamLease`. `DeliveryPolicy::Ordered` returns unsent data on backpressure, `Latest` replaces pending data, and `Lossy` reports drops with `HostEvent::Gap`. Source names prefixed with `"surface:"` are reserved for hosted surfaces and rejected by `register_stream`. Remove the subscription or change its config to close the lease.
- `"host"` alone allows all registered namespaces. `pub const permissions = ["host", "host:math"]` allows only `math`. Namespace names use 1–64 ASCII letters, digits, hyphens or underscores.

#### Run a custom host with hot reload

Pass your registry to `glui::cli(hosts)` or `glui::cli_with_options(hosts, options)`. Run your binary instead of the stock runtime so your registrations remain available across reloads:

```text
<host> --dev <abs-gluic> <abs-project> <entry>
```

Use absolute paths to the `gluic` executable and the Gleam project directory. Pass the entry module name (for example, `main`). Use `packages/glui`, `gluic`, and the Rust runtime from the same Glui revision so their ABIs match.

Set `RunOptions::fonts` to register host font files by family in every window, including after reload. Set `RunOptions::dev_bindings` to [change or disable inspector shortcuts](testing-and-debugging.md) without disabling hot reload.

### 2. Hosted Surfaces (`glui.surface`)

For high-frequency, stateful, interactive visual engines (such as terminal emulators, video players, maps, PDF viewers, or custom editors), keep the engine's internal state and data streams inside Rust/native code and mount a managed visual leaf from Gleam:

```gleam
glui.surface("terminal_viewport", tab.id, props_bytes)
```

- **Gleam contract & events**: `glui.surface(kind, key, props)` takes a registered `kind`, a window-unique `key` (up to 64 KiB), and binary `BitArray` `props` (whole bytes, up to 10 MiB). Mounting requires `"host"` (and matching `"host:<kind>"` if namespaced grants are used). To receive low-frequency semantic events emitted by the surface, subscribe with `subscription.host(key, "surface:" <> kind, <<>>, OnEvent)` (the config must be empty).
- **Rust registration & lifecycle**: Register factories with `HostRegistry::register_surface(kind, factory)` on desktop (or `SurfaceCatalog::register` with `WebHost::configured` on web). Implement [`SurfaceFactory`](../crates/runtime-core/src/surface.rs) (`validate`, `mount`, optional `session_version`) and `HostedSurface` (`set_props`, `geometry_changed`, `prepare`, `unmount`). Optional hooks include `focusable()`, `input()`, `cursor()`, `text_client()`, `semantics()`, `frame_rejected()` and `detach_session()`. `HostedSurface` does not require `Send + Sync`, so UI-thread-only libraries are supported.
  - Glui validates the full candidate scene before commit. Duplicate `(kind, key)` pairs or failed staging reject the update without starting resources. Reparenting or keyed reordering within a window preserves the live mount.
- **Independent scheduling & portable rendering**: A cloneable, generation-bound `SurfacePort` (`invalidate()`, `request_frame_at(deadline)`, `emit(bytes)` up to 256 KiB) drives visual repaints without invoking Gleam `update` or faking `subscription.frame`. `geometry_changed` delivers `SurfaceGeometry` (`content_size_px`, `scale_factor`, `local_to_window`, `visible_clip`, `visible`, `size_epoch`), separating size/scale changes from scroll/clip updates and suspending hidden, zero-sized, or occluded mounts. `prepare` returns `Result<Option<SurfaceFrame>, PrepareError>`:
  - `SurfaceFrame::Pixels(PixelFrame)`: always supply a complete immutable RGBA8 snapshot (`AlphaMode::Straight` or `Premultiplied`, `1..=16384` px per side, checked stride, strictly increasing `revision`). Set `damage: None` for a full update or `Some(PixelDamage { base_revision, rect })` to cover all changes since the previous accepted revision in local physical pixels. The base must be older than `revision` and the rect must be within the frame. `wgpu-gui` uploads the full snapshot if the base is unavailable.
  - `SurfaceFrame::Draw(SurfaceDraw)`: bounded retained drawing built via `SurfaceDraw::builder(revision)` (`fill_rect`, `fill_rounded_rect`, `line`, `push_clip`/`pop_clip`, `image`, `text`, `monospace_run`, `fragment`; up to 16,384 commands, 262,144 glyphs, clip depth 64).
    Use `PrepareContext.text.resolve_grid` and `grid_line` to shape fixed-column rows. Cache `TextFragment`s while `is_current` matches the font collection and scale. Repeated placements in one draw share retained bytes but each counts toward the glyph limit.
  - Frames are capped at **64 MiB** individually (**128 MiB** aggregate across mounted surfaces) and replay immutably across `wgpu-gui`, `vello-gpu`, `cpu`, and `web`.
  - Check `PrepareContext.limits` and the builder’s `remaining_commands()`, `remaining_glyphs()`, and `remaining_bytes()` before drawing. `available_bytes` includes the space reclaimed by replacing this mount’s frame. A `PrepareError::Limit` keeps the previous frame and input active, calls `frame_rejected(limit)`, and sets `SurfaceStatus.last_rejection` until acceptance or fatal failure. Invalidate to retry with a smaller frame. Malformed frames and host errors propagated with `?` are fatal and close the port.
- **Keyboard & focus**: Focusable surfaces receive `SurfaceInput::Focus(bool)`, `SurfaceInput::ModifiersChanged` and `SurfaceInput::Keyboard(SurfaceKey)`. [`SurfaceKey`](../crates/runtime-core/src/surface/input.rs) reports physical and logical keys (including `Key::Dead`), `key_without_modifiers`, `location`, and `modifier_details`. Use `text_with_all_modifiers` for platform-provided text including modifier effects, distinct from `text` for insertion.
  - Keyboard arbitration runs in strict order: `Escape` cancelling active pointer/scrollbar/surface capture → runtime/DevTools hotkeys → inspector pause guard → active IME composition → modal/layer `Escape` → application capture listeners (`glui.listen(..., True, ...)`) → focused `HostedSurface` → unconsumed application target/bubble handlers & subscriptions → default navigation, with physical-key press ownership and pointer capture cancellation on blur/modal/unmount.
- **Pointer & cursor**: `Pointer(SurfacePointer)` reports local physical coordinates, modifiers and buttons including `MouseButton::Middle`. `Wheel(SurfaceWheel)` reports `Pixel`, `Line` or `Page` units. Override `HostedSurface::cursor(local_px)` to choose a cursor by position. During capture the position can fall outside the surface. Invalidate to refresh the cursor without pointer motion.
- **IME & accessibility**: Optional [`TextClient`](../crates/runtime-core/src/surface/text.rs) plugs directly into Glui's shared IME pipeline (including transformed caret rectangles and single-delivery commits), and optional [`SurfaceSemantics`](../crates/runtime-core/src/surface/semantics.rs) exposes a validated semantic subtree (up to 4,096 nodes, 1 MiB text) mapped onto monotonic AccessKit node IDs.
- **Hot-reload persistent sessions**: Factories can opt into surviving compatible same-authority reloads (such as `glui dev`) by returning `Some(version)` from `SurfaceFactory::session_version()`, detaching durable state in `HostedSurface::detach_session() -> Option<SurfaceSession>`, and reading `ctx.session` in `mount`. Two visual generations never own a session concurrently; incompatible schemas, changed versions, revoked permissions, or failed reloads never leak sessions. **Contract:** `SurfaceSession` must contain only host-owned state—never store VM values, Gleam closures, old `SurfacePort`s, `NodeId`s, or platform window handles inside it.

### 3. Sidecar Executables (`"sidecar"`)

`effect.sidecar` spawns native executables located inside the directory specified by `GLUI_SIDECAR_DIR` without requiring Cargo or a custom Rust binary ([`crates/runtime/src/app/effects/sidecar.rs`](../crates/runtime/src/app/effects/sidecar.rs)):

- **Dedicated directory**: Point `GLUI_SIDECAR_DIR` to a trusted directory that the application itself cannot write to. Sidecars run with the **current user's OS privileges** and are not constrained by the package's `permissions` manifest.
- **Name & binary checks**: Helper names must be 1–64 ASCII characters matching `[A-Za-z0-9_-]`. On Windows, `.exe` is appended automatically. Symbolic links, scripts, path traversal, and files lacking native executable magic bytes (ELF on Linux/Unix, Mach-O on macOS, `MZ` on Windows) are rejected.
- **Protocol & limits**: Input UTF-8 is written to `stdin` until EOF; the helper writes UTF-8 to `stdout` (up to 10 MiB; `stderr` is discarded) and exits with status `0`. Timeouts must be in `1..=120000` ms. On timeout or cancellation, the child process is terminated and reaped.

## Extending a Custom Runtime at Compile Time

Application authors do not need to write Rust. If you maintain a custom Glui runtime and want to add a built-in pure compute module (modeled after `effect.markdown`), Glui uses compile-time registration rather than dynamic library loading:

1. **Declare typed Gleam constructors** in [`packages/glui/src/glui/effect.gleam`](../packages/glui/src/glui/effect.gleam).
2. **Update the shared ABI schema** in [`crates/bytecode/src/abi.rs`](../crates/bytecode/src/abi.rs) (`SCHEMAS`). At compile time, [`compiler/lower/contract.rs`](../compiler/lower/contract.rs) (`verify_abi`) checks constructor ordering, arity, and field labels against `SCHEMAS`.
3. **Decode & bind in `runtime-core`**: Decode the new `abi::Effect` variant in [`crates/runtime-core/src/app/effects/job.rs`](../crates/runtime-core/src/app/effects/job.rs) and register pure `Send` Rust computation via [`backend::Module::register`](../crates/runtime-core/src/app/effects/backend.rs) with explicit size budgets.
4. **Keep VM state on the main thread**: Pass only owned data to background workers—never send VM values, windows, or Gleam callbacks across threads. Services that touch devices, OS APIs, or storage belong on the permission-checked `EffectBackend` queues rather than pure compute modules.
