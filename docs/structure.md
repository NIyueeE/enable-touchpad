# Project structure

> English | [简体中文](structure.zh.md)

| Path | Purpose |
|------|---------|
| `.agents/skills/use-remote-windows/` | project-owned Agent Skill forked from `OrayDev/awesun-cli-skill` v1.0.6 (MIT): UIA-first remote-Windows workflow with Windows-MCP as the required engine, explicit injected-input handoff, plus the upstream `awesun-cli` scenario guides and coordinate helper |
| `.agents/skills/use-remote-windows/windows/` | pinned Windows-MCP dependency manifest and the Windows `-Mode Check` / `-Mode Install` bootstrap |
| `.agents/skills/use-remote-windows/scripts/bootstrap_remote_windows.py` | Linux-side preflight/prepare/install helper for AweSun sessions, file staging, restored-forward probing, tunnel creation and the bootstrap state file |
| `.agents/skills/use-remote-windows/scripts/remote_windows.py` | local MCP adapter for `doctor`, `tools` and `call` against the AweSun-forwarded Windows-MCP endpoint, reading the bootstrap state when present |
| `.agents/skills/use-remote-windows/references/field-notes.md` | observed environment constraints, implementation status and live validation history |
| `.agents/skills/use-remote-windows/tests/test_remote_windows.py` | offline adapter unit tests and mock-MCP integration tests |
| `.agents/skills/use-remote-windows/tests/test_bootstrap_remote_windows.py` | offline tests for the Linux-side bootstrap helper against a fake AweSun CLI |
| `src/lib.rs` | backend library exports and runtime API (`Backend`, `BackendStatus`) |
| `src/backend.rs` | composition root: instance lock, config, engine, watchdog, settings/enable transactions, shutdown |
| `src/config.rs` | `AppConfig` (including `feature_enabled`), `Settings` (delay, keys, language), validation, canonical key names and `config.json` first-run creation/load/save |
| `src/error.rs` | shared `BackendError` type |
| `src/keys.rs` | bindable-key allowlist, W3C/legacy name resolution and Windows VK mapping |
| `src/generator.rs` | kanata generator: tap/hold CapsLock, virtual-key mouse layer with a forced-release repair action, and the disabled pass-through config |
| `src/paths.rs` | portable user data-directory resolution |
| `src/logging.rs` | local RFC 3339 file logging, executable-directory fallback, log/trace paths and bounded tail reader for diagnostics |
| `src/instance.rs` | single-instance guard backed by an OS file lock |
| `src/engine/mod.rs` | engine boundary, compile-time platform selection and `LayerEvent` |
| `src/engine/windows.rs` | embedded kanata, dynamic loopback control port, confirmed reloads, layer supervisor with hook-observed CapsLock release, WebView2 focus handoff and stuck-layer repair |
| `src/engine/unsupported.rs` | non-Windows engine placeholder |
| `src/touchpad/mod.rs` | the only platform seam: `Touchpad` trait, `SyncOutcome`, compile-time `current()` |
| `src/touchpad/windows.rs` | Windows 11 precision-touchpad query and Ctrl+Win+F24 chord control |
| `src/touchpad/unsupported.rs` | non-Windows touchpad placeholder |
| `src/watchdog.rs` | managed desired-state policy, settle guard, failure backoff and final off cleanup |
| `src/webview_input.rs` | focused-WebView2 fallback state machine and worker: millisecond-timed layer/click handling, CapsLock restore, focus-loss handoff, synthetic mouse output while Chromium suppresses global hooks, and per-wake NDJSON tracing |
| `src/webview_input/sim.rs` | test-only deterministic virtual-clock simulator, coverage-checked fuzzing, invariant oracle and failure shrinker for the fallback state machine |
| `src/webview_trace.rs` | bounded JSON-lines trace effects and rotating trace file writer for the fallback worker |
| `etp-ffi/` | Windows-only FFI leaf: touchpad state, chord and WebView2-fallback injection, exit-chord keyboard guard with CapsLock observation, and hidden-console guard |
| `app/Cargo.toml` | product package `enable-touchpad`; Tauri dependencies are Windows-only |
| `app/src/main.rs` | product entry point: version flag, Windows Tauri launch, non-Windows stub |
| `app/src/app.rs` | localized tray menu/tooltips, settings window, single-instance callback, Tauri commands (including focused-WebView2 key forwarding and focus handoff), backend state bridge and diagnostics clipboard report |
| `app/tauri.conf.json` | window, CSP, capability and bundle configuration |
| `app/capabilities/settings.json` | least-privilege Tauri capability for backend status events |
| `app/build.rs` | runs `tauri-build` only for a Windows target |
| `app/tests/cli.rs` | `--version` smoke test for the product binary |
| `app/ui/` | Svelte 5 + TypeScript + Vite bilingual settings frontend, Vitest tests, ESLint/Prettier config |
| `app/ui/src/lib/keyBridge.ts` | pure focused-WebView2 capture-phase key routing: local gating, DOM suppression, forwarded-click pairing and synthetic CapsLock-echo state |
| `app/ui/pnpm-lock.yaml` | locked frontend dependency graph |
| `assets/` | app icon and logo assets; includes the enabled/idle, paused and mouse-layer tray icon variants |
| `tests/check-docs.sh` | self-test: a broken docs mirror must fail |
| `Cargo.toml` | workspace, shared `[workspace.package]`, workspace lints, release profile and backend package |
| `Cargo.lock` | committed (binary convention) |
| `rust-toolchain.toml` | `channel = "stable"` + clippy/rustfmt components |
| `justfile` | setup, fmt, test, UI recipes, run, checks, release and image tasks |
| `deny.toml` | cargo-deny policy: licenses / bans / advisories / sources |
| `githooks/pre-commit` | fast gates: fmt, secrets, machete, docs, frontend check/build, clippy; docs-only takes the two-gate path |
| `githooks/pre-push` | heavy gates: cargo audit, cargo deny, npm audit, frontend tests, Rust tests; a `v*` tag push runs the release review first |
| `githooks/pre-tag` | light release review: workspace version, product inheritance, `Cargo.lock`, changelog shape, clean tree / absent tag |
| `githooks/docs-only` | change-set classifier: markdown and `docs/**` only take the two-gate path |
| `githooks/check-docs` | docs ↔ code alignment: commands, lints, recipes, mirrors, CI/release/frontend wiring |
| `githooks/check-secrets` | staged secret scan; CI supports a commit range |
| `.github/actions/rust-setup/action.yml` | composite Rust setup: toolchain, cache, cargo tools, optional `just` |
| `.github/actions/frontend-setup/action.yml` | composite Node/pnpm setup and locked frontend install |
| `.github/actions/rust-gates/action.yml` | composite gates: `just verify` / `build-release` / `deps` / `image` |
| `.github/targets.json` | release and test-build matrix: Linux x86_64/arm64, macOS arm64/x86_64, Windows x86_64 |
| `.github/workflows/ci.yml` | CI: classify; secret scan; Rust/frontend gates; platform tests and Windows Tauri clippy; workflow/hook lint; required `full check chain` gate |
| `.github/workflows/release.yml` | tag push (`v*`) → preflight → draft release + five archives/checksums + product SBOM + attestations + GHCR image → protected publish |
| `.github/workflows/test-build.yml` | manual per-commit test builds from the shared target config |
| `.github/workflows/security.yml` | weekly/manual cargo audit + cargo deny + pnpm audit; advisory Rust and pnpm freshness |
| `.github/dependabot.yml` | weekly grouped actions, cargo and npm dependency updates |
| `AGENTS.md` | rules for AI coding agents (and humans) |
| `HANDOFF.md` | agent handoff: current state, decisions, open threads |
| `CONTRIBUTING.md` | how to contribute |
| `SECURITY.md` | vulnerability reporting policy |
| `LICENSE` (+ `LICENSE-MIT` / `LICENSE-APACHE`) | MIT OR Apache-2.0 |
| `Containerfile` | scratch image; the `BIN` build arg comes from `just image` |
| `.dockerignore` | image build context: only the binary and `Containerfile` |
| `.editorconfig` | cross-editor formatting basics |
| `docs/` | modular documentation (this directory) |

See also: [Checks](checks.md) · [Lint policy](lint-policy.md) · [Release](release.md)
