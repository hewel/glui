# Testing, Debugging & Performance

Glui includes an in-window inspector with time-travel replay, JSON snapshot export, a read-only local IPC inspector, a headless `.smoke` test runner with AccessKit and pixel assertions, and frame/stage performance instrumentation.

## In-Window Inspector & Time-Travel

Developer tools are enabled automatically in `glui dev` (and `glui preview`), or in a normal `glui run` window by setting `GLUI_INSPECT=1`.

Rust hosts can use `glui::cli_with_options` or `glui::run_with_options` with `RunOptions::dev_bindings` set to `DevBindings::Disabled` to leave F6–F12 to the app, or `DevBindings::Modified(modifiers)` to require an exact modifier match. This does not disable hot reload. Bare Escape still dismisses diagnostics and exits replay.

| Shortcut | Action |
| --- | --- |
| `F12` | Toggle the inspector overlay panel (closing it resumes live mode) |
| `F6` | Open the panel and cycle selection across scene nodes (wraps back to hover mode) |
| `F7` | Toggle dirty-binding highlights and CPU damage-region outlines |
| `F10` | Open the panel and rewind one frame in history |
| `F9` | Step forward one frame during replay (automatically resumes live at the latest frame) |
| `F8` | Exit replay and resume live state |
| `F11` | Export an inspector snapshot JSON to `GLUI_TRACE_FILE` |
| `Esc` | Dismiss an error banner, or close the inspector/overlays and resume live state |

- **Replay semantics & history limits**: Time-travel re-renders stored models without re-running effects or rolling back persisted I/O. History retains up to **64 frames** and **16 MiB**; if a model exceeds size/traversal bounds or contains unmeasurable values (`Closure`, `Dict`, `BitArray`), only the current frame is kept.
- **Privacy masking**: Nodes marked `a11y_private` or `mode("password")` have their text masked as `"[private]"` in inspector snapshots, and error diagnostics on trees containing private nodes redact detailed text. Model summaries report string byte lengths (`String(<len> B)`) rather than raw contents, though node IDs are exported—do not put secrets or PII in node `id`s.
- **Opt-in crash/runtime reports**: Set `GLUI_REPORT_DIR` to retain up to 8 rotating JSON diagnostic reports (`glui-0.json`..`glui-7.json`, without model payloads or user paths).

## Snapshot Export

Export a one-shot headless snapshot of the component catalog as JSON:

```sh
./glui inspect --entry showcase
```

To capture an interactive state, start the editor with a trace path, make a change and press `F11`. Open the resulting `trace.json` in a JSON viewer.

```sh
GLUI_TRACE_FILE="$PWD/trace.json" ./glui dev --entry editor
```

## Local Read-Only IPC Inspector

Enable the **Glui Inspector Protocol v1** when launching a compiled `.glui` package directly with the desktop runtime (or via `glui::RunOptions` when embedding):

```sh
glui app.glui --inspector-socket /tmp/glui.sock --inspector-token-file /tmp/glui.token
```

Supply both flags together, or pass `glui::InspectorConfig` through `glui::RunOptions` to `glui::run_with_options` (the SDK `glui dev` subcommand does not accept these flags directly). The runtime creates a token file containing a random 64-hex-digit bearer token and removes it on shutdown.

Send newline-delimited JSON (NDJSON) over the Unix domain socket or Windows named pipe. Each request is `{id, method, params}` with a string or integer `id` and an object `params`. Start within 5 seconds with `{"id":1,"method":"hello","params":{"protocol":1,"token":"<token file contents>"}}`. Replies are `{id, ok: true, result}` or `{id, ok: false, error: {code, message}}`. A failed handshake closes the connection.

Read-only methods: `windows.list`, `tree.snapshot`, `node.describe`, `node.query`, `focus.current`, `scroll.position`, `metrics.read`, and `wait.for`. For `tree.snapshot` and `node.query`, pass the opaque `next_cursor` string back as `cursor` with the same query. Pages default to 100 nodes (maximum 200). Restart pagination on `stale_cursor`: the VM incarnation or `scene_revision` changed.

Limits: four clients, one outstanding request per client, 16 KiB requests, 512 KiB replies, 30 seconds idle, 3 seconds to write a reply, and `wait.for` timeouts of 1–10,000 ms. Other error codes are `parse_error` (invalid JSON), `invalid_request` (bad envelope), `method_not_found`, `invalid_params` (including unknown fields or malformed cursors), `unauthorized`, `unsupported_protocol`, `busy`, `request_too_large`, `response_too_large`, `not_found`, `stale_ref`, and `not_scrollable`.

## Headless `.smoke` Tests

`glui test` compiles and executes `test/**/*.smoke` in lexicographical order (or `test/<entry>.smoke` when given `--entry`). Each scenario runs in an isolated temporary storage directory (overridable via `GLUI_SMOKE_DIR`), and `restart` reloads the app against that same directory. See [`examples/test/counter.smoke`](../examples/test/counter.smoke), [`examples/test/todos.smoke`](../examples/test/todos.smoke), and [`examples/test/kanban.smoke`](../examples/test/kanban.smoke).

Blank lines and `#` comments are ignored. Multi-argument commands separate fields with ` | ` (except whitespace-separated `await_surface_ready` and `await_surface_revision`). Every action (except `wait`, `await_idle`, `await_surface_*`, and pure assertions) steps a 16 ms frame and paints offscreen via the CPU renderer. To test packages that use registered host operations, streams, or hosted surfaces, embed `glui::smoke(path, scenario, hosts)` with a populated `HostRegistry`.

### Actions & Control

| Command | Behavior |
| --- | --- |
| `http_fixture` | Start an ephemeral loopback HTTP server and expose `$ORIGIN` in the script |
| `frame WxH` | Resize the headless viewport (`1..=8192`, `W*H <= 16,777,216`) and dispatch `resize` |
| `click LABEL` / `click_id ID` | Hit-test and click a button by exact text or any node by `#ID` |
| `input TEXT` / `submit` | Fill or submit the first input node |
| `input_at ID \| TEXT` | Focus `#ID` and replace its full text |
| `ime_commit ID \| TEXT` | Focus `#ID` and send IME `Enabled`, `Preedit`, and `Commit` events |
| `key ID \| CHORD` | Focus `#ID` and send a key chord (e.g., `Enter`, `Shift+Tab`, `Ctrl+Z`, `ArrowRight`) |
| `focus ID` / `blur ID` | Focus `#ID`, or assert focus and blur it |
| `drag FROM \| TO [\| FRAMES]` | Drag from `#FROM` to `#TO` over optional step frames (`drag_cancel` cancels instead of dropping) |
| `dispatch ID \| EVENT [\| PAYLOAD]` | Dispatch an event directly to `#ID` |
| `wheel ID \| dx,dy` / `wheel_at ID \| dx,dy` | Dispatch a wheel/scroll event to `#ID`, or send `PointerEntered` + `Wheel` at the center of `#ID` |
| `event NAME \| VALUE` | Dispatch an app-level event (e.g., `event key \| Ctrl+s`) |
| `platform NAME \| VALUE` | Inject a host preference/platform event (e.g., `platform locale \| en_US.UTF-8`, `platform contrast \| high`, `platform motion \| reduced`) |
| `repeat N \| ID` | Click `#ID` `N` times (`1..=100,000`) |
| `tick MS` / `await_motion` | Advance the virtual clock by `MS` ms and paint, or step 16 ms frames until finite motion settles (10 s limit) |
| `wait TEXT` / `await_idle` | Advance frames until `TEXT` appears (5 s wall limit), or until effects/I/O settle |
| `await_surface_ready KIND KEY` | Pump deadlines, layout, and surface preparation (5 s limit) until the mounted `(KIND, KEY)` surface accepts any frame (whitespace-separated; fails immediately on surface error) |
| `await_surface_revision KIND KEY MIN` | Same as `await_surface_ready`, waiting until the mounted `(KIND, KEY)` surface reaches revision `>= MIN` without requiring a Gleam update |
| `reload` / `restart` | Hot-reload the package in place, or close cleanly, wait for pending I/O, reload against the same storage directory, and reopen |
| `rewind N` / `resume` / `debug KEY` | Drive time-travel and inspector hotkeys (`debug F12`, `debug F7`, `debug Escape`, etc.) |
| `recover ID \| REASON` | Click `#ID`, assert a runtime error matching `REASON`, and verify recovery |
| `snapshot PATH` | Write the current RGBA8 frame to `PATH` |

### Assertions

| Assertion | Checks |
| --- | --- |
| `see TEXT` / `absent TEXT` | Exact non-private node text presence or absence |
| `before LEFT \| RIGHT` | Scene tree ordering between two node texts |
| `pin TEXT` / `stable TEXT` | Record a node's `NodeId` and assert it stays identical across updates |
| `focused ID` | Assert `#ID` currently holds focus |
| `max_nodes N` | Assert total scene node count `<= N` |
| `image LABEL` | Assert a labeled image node has decoded pixels and visible bounds |
| `initial` / `changed` | Compare the current pixel buffer to the first frame |
| `matches REL_PNG` | Pixel-exact RGBA8 comparison against a PNG relative to the `.smoke` directory (pin fonts/OS for text snapshots) |
| `selection ID \| anchor..caret` | Assert UTF-8 byte offsets of `#ID`'s text selection |
| `scroll_pos ID \| x,y` | Assert `#ID`'s logical-pixel scroll offset |
| `a11y ROLE \| NAME [\| prop=val ...]` | Assert an AccessKit node matches (use `*` as wildcard; supports `disabled`, `expanded`, `selected`, `focused`, `live`, `atomic`, `value`; `a11y_focused` restricts to the focused node) |

Example semantic assertions (no fragile screenshots required):

```text
a11y Button | Save | disabled=false
a11y_focused MultilineTextInput | Body | value=hello\n
selection body | 6..6
scroll_pos list | 0,40
```

## Rendering Backends & Vulkan Pipeline Cache

Desktop windows select a rendering backend in preference order ([`crates/runtime/src/app/renderer.rs`](../crates/runtime/src/app/renderer.rs)):

1. **`wgpu-gui`** *(default)*: Direct-to-swapchain WGSL geometry pipeline with glyph, vector, and texture atlases (rejects CPU-emulated `wgpu` adapters). Force exclusively with `GLUI_RENDERER=wgpu-gui`.
2. **`vello-gpu`**: Vello GPU compute backend (`anyrender_vello`). Selected via `GLUI_RENDERER=vello` (or `vello-gpu`), or automatically if `wgpu-gui` initialization fails.
3. **`cpu`**: `anyrender_vello_cpu` + `softbuffer` with damage tracking. Selected via `GLUI_RENDERER=cpu`, when built with `GLUI_GPU=0` (`--no-default-features`), or automatically on GPU init failure / `DeviceLost`.

On supported Vulkan devices, `vello-gpu` caches compiled pipelines under `glui/pipelines` inside the user cache directory (`$XDG_CACHE_HOME` / `~/.cache` on Unix, `%LOCALAPPDATA%` on Windows) with CRC32 validation. The cache is disposable; missing, corrupt, or unwritable files never disable GPU rendering.

## Performance Profiling

### Interactive Profiling (`GLUI_PERF`)

```sh
GLUI_PERF=1 ./glui run --entry data
GLUI_PERF=json ./glui run --entry data
```

- Every **120** presentations, reports batch `frame` and `input` percentiles (`P50`, `P95`, `P99`, `max`).
- On backend switch or clean window close, reports `cold_frame_us` (first frame) plus a rolling steady-state summary over the last **2,048** presentations (`P50`/`P95`/`P99`/`max` for `frame_us` and `input_us`, `P50`/`P95` per-stage `update`/`layout`/`scene_encode`/`acquire`/`render_submit`/`present_return`/`cpu_present` breakdowns and work counters, plus skip counts, device losses, and CPU fallbacks).
- **Boundaries**: `frame` spans frame preparation through renderer return; `input` spans the earliest pending redraw-triggering input event through renderer return (including retry delays). Neither measures monitor scanout.
- Set `GLUI_PERF=json` for JSON lines (microseconds), or `GLUI_PERF=frames` / `GLUI_PERF_FRAMES=1` for per-frame JSON records.

### Machine-readable streams

Use separate absolute paths for each stream. Files are appended as NDJSON (one JSON object per line); human messages stay on `stderr`.

- `GLUI_PERF_OUTPUT` redirects enabled performance and renderer JSON from `stderr`. Each record has `schema_version: 1` and a `type` (`frame`, `batch`, `steady`, `smoke_frame`, `pipeline`, `renderer`, or `gpu_allocator`). Window timings use the logical `window` key. An invalid destination warns once and disables JSON output.
- `GLUI_DIAGNOSTICS_OUTPUT` enables native compiler diagnostics and redirects them from `stderr`, including with `GLUI_DIAGNOSTICS=1`. Each record has `schema_version: 1`, `source: "glui"`, `severity`, `phase`, `title`, `message`, `hint`, `path`, `span`, and `related`. Spans use byte offsets and zero-based lines and UTF-16 columns.
- `GLUI_SLOT_TRACE` accepts an absolute path or `-` for `stderr`. Records include `schema_version: 1`, `type: "slot_trace"`, and a `session` shared by windows on the same trace sink. Group by `session` before comparing `turn` numbers across appended runs.

### Headless Offscreen Benchmark (`glui bench`)

```sh
./glui bench --entry data
```

Warms up the initial frame, runs 15 CPU offscreen frames exercising wheel or hover interaction, and prints JSON medians/P95/max and stage timings.

### Platform Notes

- Transparent windows require a compatible GPU and desktop compositor.
- System tray, native menus, and global shortcuts depend on active desktop services.
- On Wayland, top-level window placement is controlled by the compositor.

## Environment Variable Reference

| Variable | Effect |
| --- | --- |
| `GLUI_RENDERER` | Force desktop renderer: `wgpu-gui`, `vello` / `vello-gpu`, or `cpu` |
| `GLUI_GPU` | Set `0` when building from source to disable the `gpu` Cargo feature |
| `GLUI_CPU_GLYPH_CACHE` | Enabled by default; set `0` / `false` / `off` to disable CPU glyph caching |
| `GLUI_GPU_ALLOC_REPORT` | Set `1` to emit renderer activation and allocator JSON |
| `GLUI_PERF_OUTPUT` | Absolute file path for enabled performance and renderer JSON (default: `stderr`) |
| `GLUI_DIAGNOSTICS` | Set `1` to emit structured native compiler diagnostic JSON on `stderr` (or `GLUI_DIAGNOSTICS_OUTPUT`) |
| `GLUI_DIAGNOSTICS_OUTPUT` | Absolute file path for native compiler diagnostic JSON |
| `GLUI_PRIV_DIR` | Override the `priv/` asset root directory during compilation |
| `GLUI_BUILD_OUTPUT` | Override the compiled `.glui` output directory |
| `GLUI_PERF` | `1` (readable summary), `json` (JSON lines in µs), or `frames` (per-frame JSON) |
| `GLUI_PERF_FRAMES` | Set `1` to emit per-frame JSON records independently of `GLUI_PERF` |
| `GLUI_INSPECT` | Enable DevTools in normal `run` windows; unset, empty, `0`, or `false` disables them |
| `GLUI_TRACE_FILE` | Output path for `F11` trace export (filename must be `trace.json`) |
| `GLUI_REPORT_DIR` | Directory for opt-in rotating runtime error JSON reports |
| `GLUI_SLOT_TRACE` | `-` (`stderr`) or absolute file path for per-turn JSON slot reactivity traces |
| `GLUI_REACTIVITY_REPORT` | `-`, `1`, or absolute file path for compiler reactivity fallback JSON |
| `GLUI_FORCE_FRAGMENT` | Set `1` to force fragment lowering in the compiler (differential testing) |
| `GLUI_DATA_DIR` | Override the sandbox storage root for files and SQLite databases |
| `GLUI_SMOKE_DIR` | Override storage directory for headless `smoke`/`inspect`/`snapshot`/`bench` |
| `GLUI_SIDECAR_DIR` | Directory containing trusted native helper executables for `effect.sidecar` |
| `GLUI_LOCALE` | Override host locale reported to `i18n.system_locale` |
| `GLUI_REDUCED_MOTION` | Override motion preference (`1`/`true`/`reduced` vs. `0`/`false`/`full`) |
| `GLUI_HIGH_CONTRAST` | Override contrast preference (`1`/`true`/`high` vs. `0`/`false`/`normal`) |
| `GLUI_ACCENT` | Override system accent color (e.g., `#235f50` or `off`) |
| `GLUI_HOME` | Override installed SDK toolchain root (`versions/`, `bin/`, `current`) |
| `GLUI_ISCC` / `GLUI_APPIMAGETOOL` | Override Inno Setup (`ISCC.exe`) or `appimagetool` paths during `glui package` |
| `GLUI_SIGNTOOL` / `GLUI_TIMESTAMP_URL` | Override Windows SignTool path or RFC 3161 timestamp server when using `glui package --sign` |
| `GLUI_WEB_COMPILER` | `1` (default) or `0` to include or omit the browser WASM compiler in `web/` builds |
