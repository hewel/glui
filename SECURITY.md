# Security Policy

## Trust Boundaries

Before reporting a security issue, please review Glui's documented security model (see also [docs/effects-and-security.md](docs/effects-and-security.md)):

- **`.glui` packages are executable programs**, not a safe data-interchange format. Running an untrusted `.glui` package or packaged binary is equivalent to running untrusted code. Always run only trusted builds.
- **`pub const permissions` is an API gate, not an OS sandbox.** Capability declarations restrict which Glui runtime APIs a package can invoke and partition app-local files/SQLite databases by project and entry, but they do not replace OS process isolation or platform code signing.
- **`host` and `sidecar` extensions require explicit opt-in** and execute native code. `sidecar` executables run with the current user's OS privileges; `GLUI_SIDECAR_DIR` must point to a dedicated, trusted directory not writable by the application.
- **Local IPC inspector (`--inspector-socket` / `--inspector-token-file`)** is opt-in and read-only, gated by a per-session random bearer token file.
- **Inspector snapshots & error diagnostics** mask nodes marked `a11y_private` or `mode("password")` and summarize model strings by byte length, but node `id`s are exported—avoid placing secrets or personal data in node IDs.

## Reporting a Vulnerability

**Do not open a public GitHub issue for security vulnerabilities.**

Once this repository is published on GitHub, please report suspected security vulnerabilities privately using GitHub's **Security Advisories (Private Vulnerability Reporting)** feature in the repository's **Security** tab, or contact the maintainers directly through a private channel.

Please include:

- A clear description of the vulnerability and its impact (e.g., bytecode verifier bypass, `cap-std` storage sandbox escape, sidecar path/binary validation bypass, IPC inspector auth bypass, or renderer/VM memory safety bug).
- Minimal reproduction steps, `.gleam` source, or `.smoke` script.
- Affected Glui version/commit, OS, CPU architecture, and renderer backend (`wgpu-gui`, `vello-gpu`, `cpu`, or `runtime-web`).

We aim to acknowledge reports promptly, confirm affected versions, and coordinate a fix before public disclosure.
