# Project structure

> English | [简体中文](structure.zh.md)

| Path | Purpose |
|------|---------|
| `src/lib.rs` | backend library: module exports and the headless Windows `run()` composition root |
| `src/main.rs` | binary entry point: `--version` and the non-Windows stub |
| `src/config.rs` | `AppConfig` model, defaults, validation, `config.json` load/save |
| `src/error.rs` | shared `BackendError` type |
| `src/keys.rs` | bindable-key allowlist, W3C/legacy name resolution and Windows VK mapping |
| `src/generator.rs` | kanata config generator: `tap-hold-press` CapsLock, mouse layer, configured keys |
| `src/paths.rs` | portable user data-directory resolution |
| `src/logging.rs` | file logging setup with an executable-directory fallback |
| `src/instance.rs` | single-instance guard backed by an OS file lock |
| `src/engine/mod.rs` | engine boundary, compile-time platform selection and `LayerEvent` |
| `src/engine/windows.rs` | embedded kanata, loopback layer monitor and lazy auto-repeat-filter install |
| `src/engine/unsupported.rs` | non-Windows engine placeholder |
| `src/touchpad/mod.rs` | the only platform seam: `Touchpad` trait, `SyncOutcome`, compile-time `current()` |
| `src/touchpad/windows.rs` | Windows 11 precision-touchpad state query and Ctrl+Win+F24 chord control |
| `src/touchpad/unsupported.rs` | non-Windows touchpad placeholder |
| `src/watchdog.rs` | desired-state policy: layer on/off, settle guard, failure backoff |
| `etp-ffi/` | Windows-only FFI leaf crate: touchpad state query, chord injection, auto-repeat filter |
| `assets/` | retained icon/logo assets: multi-size `icon.ico` (exe resource), `icon_16.png` / `icon_32.png` for a future frontend, `src/` original artwork, `make_icons.py` regeneration script |
| `build.rs` | embeds `assets/icon.ico` as the executable's icon resource (skipped with a warning where no Win32 resource compiler exists) |
| `tests/cli.rs` | smoke test for the binary's `--version` output |
| `tests/check-docs.sh` | self-test: a broken docs mirror must fail |
| `Cargo.toml` | manifest: workspace plus root package, strict `[lints]`, tuned release profile, package metadata |
| `Cargo.lock` | committed (binary convention) |
| `rust-toolchain.toml` | `channel = "stable"` + clippy/rustfmt components |
| `justfile` | `just setup` (hooks + tools) / `fmt` / `test` / `check` (local hooks) / `verify` (CI/release deterministic gates) / `build-release` / `image` (static musl + GHCR smoke test) / `deps` / `freshness` / `docs-gate-selfcheck` / `tag-check` / `tag` |
| `deny.toml` | cargo-deny policy: licenses / bans / advisories / sources |
| `githooks/pre-commit` | fast gates: fmt, secrets, machete, docs, clippy; a docs-only change takes the two-gate path |
| `githooks/pre-push` | heavy gates: audit, deny, test; a docs-only push takes the docs gate; a `v*` tag push runs the release review first |
| `githooks/pre-tag` | light release review: tag↔version, `Cargo.lock`, changelog shape, clean tree / absent tag, advisory checklist |
| `githooks/docs-only` | change-set classifier: all docs paths → the two-gate path; CI calls the same script |
| `githooks/check-docs` | docs ↔ code alignment gate: commands in both directions, lints, recipes, mirrors, CI/release wiring |
| `githooks/check-secrets` | secret scan on staged changes, or on a commit range in CI |
| `.github/actions/rust-setup/action.yml` | composite setup: Rust toolchain, cache, cargo tools, optional `just` |
| `.github/actions/rust-gates/action.yml` | composite gates: `just verify` / `build-release` / `deps` / `image` |
| `.github/targets.json` | release and test-build target matrix: Linux x86_64/arm64, macOS arm64/x86_64, Windows x86_64 |
| `.github/workflows/ci.yml` | CI: classify; diff secret scan; shared Rust gates; macOS/Windows tests; actionlint/shellcheck/check-docs self-test; always-present `full check chain` gate |
| `.github/workflows/release.yml` | tag push (`v*`) → preflight → draft release + five archives/checksums + SBOM + attestations + GHCR image → protected publish |
| `.github/workflows/test-build.yml` | manual per-commit test builds from the shared target config |
| `.github/workflows/security.yml` | weekly/manual `cargo audit` + `cargo deny`; advisory `cargo outdated` |
| `.github/dependabot.yml` | weekly grouped actions + cargo dependency updates |
| `AGENTS.md` | rules for AI coding agents (and humans) |
| `HANDOFF.md` | agent handoff: current state, decisions, open threads |
| `CONTRIBUTING.md` | how to contribute |
| `SECURITY.md` | vulnerability reporting policy |
| `LICENSE` (+ `LICENSE-MIT` / `LICENSE-APACHE`) | MIT OR Apache-2.0 |
| `Containerfile` | scratch image; the `BIN` build arg comes from `just image` |
| `.dockerignore` | image build context: only the binary and `Containerfile` |
| `.editorconfig` | cross-editor formatting basics |
| `.agents/skills/` | project-level skill root: each `<name>/SKILL.md` (or `<name>.md`) is discovered for sessions in this repo; `.gitkeep` keeps the empty directory tracked |
| `docs/` | modular documentation (this directory) |

See also: [Checks](checks.md) · [Lint policy](lint-policy.md) · [Release](release.md)
