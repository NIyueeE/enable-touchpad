# Project structure

> English | [简体中文](structure.zh.md)

| Path | Purpose |
|------|---------|
| `src/main.rs` | headless backend entry point: version flag, config load, engine start, watchdog, repeat filter, lifecycle |
| `src/config_store.rs` | `config.json` persistence: load, first-run default file, atomic save |
| `src/logging.rs` | file logging setup with a fallback to the executable directory |
| `src/watchdog.rs` | precision-touchpad state watchdog and deterministic soft-toggle corrections |
| `etp-core/` | cross-platform domain layer: config model, key allowlist, kanata config generator (unit-tested on Linux) |
| `etp-platform/` | single platform-adaptation layer: `Platform` trait + Windows adapter (embedded kanata engine, touchpad state) and non-Windows fallback |
| `etp-ffi/` | Windows-only FFI leaf crate: touchpad state query, Ctrl+Win+F24 chord injection, auto-repeat filter, named-mutex instance lock |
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
