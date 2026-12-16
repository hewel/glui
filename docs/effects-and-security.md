# Effects, Permissions & Extensions

Pure Glui apps implement `init() -> Model`, `update(model, msg) -> Model`, and `view(model) -> glui.Node(Msg)`. When an app needs I/O, timers, storage, networking, native desktop integration, or custom Rust/native helpers, it uses Elm-style effects, subscriptions, and an explicit capability manifest.

## Effects and Subscriptions

See [`examples/src/notepad.gleam`](../examples/src/notepad.gleam) and [`examples/src/todos.gleam`](../examples/src/todos.gleam) for complete examples.

To run side effects, change both `init` and `update` to return `#(Model, effect.Effect(Msg))` and optionally add `pub fn subscriptions(model: Model) -> subscription.Subscription(Msg)`:

- **No-op & composition**: `effect.none()`, `effect.batch([...])`, `effect.sequence([...])`, and `effect.map`.
- **Async results**: Operations such as `effect.read_file("notes.txt", Loaded)` pass `Result(String, effect.Error)` to your `Loaded` message constructor. Guard against stale responses by comparing document IDs or revision counters in `update` so slower requests cannot overwrite newer edits.
- **Cancellation & scoping**:
  - `effect.named("save", eff)` replaces any in-flight task with the same key.
  - `effect.cancel("save")` requests cancellation. Cancellation does **not** roll back writes that already completed and cannot force-close native OS modal dialogs.
  - `effect.scope` / `effect.cancel_scope` group and cancel related work together.
- **Subscriptions**: `subscriptions(model)` declaratively describes active timers (`every`, `frame`), SSE streams (`sse`), file watchers (`file`), window/input events (`resize`, `focus`, `key`, `keys`, `close`, `theme`, `window_message`), and platform events (`platform`, or typed wrappers in `glui/window` and `glui/i18n`).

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
| `"host"` | Registered operations (`effect.host`, `effect.host_bytes`) and streams (`subscription.host`) |
| `"host:<namespace>"` | Restrict `"host"` to the listed module or source names. Does not grant access by itself. |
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
- `register` uses a separate bounded worker pool. `register_with_limits` and `register_bytes` accept `EndpointLimits` and an `ExecutionPolicy`: `BoundedWorker`, `ShortCpu` for short computations only, or `Service` for serialized operations in a module. Panics and overload return `Error::Platform`.
- Pass whole bytes to `effect.host_bytes` and `subscription.host`. A `register_stream` factory receives the config and a `HostSender` and returns a nonblocking lease. `Ordered` returns unsent data on backpressure, `Latest` replaces pending data, and `Lossy` reports drops with `Gap`. Remove the subscription or change its config to close the lease.
- For example, `pub const permissions = ["host", "host:math"]` allows only `math`. Names use 1–64 ASCII letters, digits, hyphens or underscores.

### 2. Sidecar Executables (`"sidecar"`)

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
