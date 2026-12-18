# HANDOFF.md — working state for agents

Agent-facing handoff notes. AGENTS.md owns the **rules**; this file owns the
**state**: where the project stands, which decisions were made and why, and
what is still open. Update this file (in the same commit) whenever you change
something the next session needs to know.

## Quick orientation

- What this repo is: `enable-touchpad` — a headless Windows 11 backend that
  briefly enables the precision touchpad while a configured layer key is held,
  using an embedded kanata engine and a state watchdog. The tray icon and
  settings window are gone; the frontend is being reconsidered.
  Live: https://github.com/NIyueeE/enable-touchpad
- Read order: AGENTS.md (rules) → this file (state) → docs/ (topic pages).
- Local loop: `just setup` (once) → `just check` (local hooks) → commit/push.
  CI/release use the context-free `just verify`, `just build-release` and
  `just deps`; `just image` smoke-tests the static musl image.
- Tests: `just test` (cargo-nextest when installed, otherwise `cargo test`).

## Current state (2026-12-18, `main`)

- **Migrated onto the current rust-agents-template infrastructure.** The
  repository now uses the template's shared composite actions
  (`.github/actions/rust-setup`, `rust-gates`), `.github/targets.json`
  five-target matrix (static Linux x86_64/arm64, macOS arm64/x86_64, Windows
  x86_64), draft-first release with SHA-256 checksums, CycloneDX SBOM and
  build attestations, GHCR image, docs-only gate path, pre-tag release review,
  weekly security workflow, tuned release profile and Containerfile. The
  docs/ and githooks/ layout and the AGENTS.md rules were taken from the
  template's v0.2.0 state.
- **Backend only.** Removed the Dioxus desktop settings window (`app.rs`), the
  tray icon/menu (`tray.rs`), the main-thread message door
  (`etp-ffi/src/window.rs`) and the cursor badge overlay
  (`etp-ffi/src/cursor_badge.rs` and the app wrapper). Removed their
  dependencies: `dioxus`, `tray-icon`, `base64`, `png`. The cursor badge and
  the future configuration UI are frontend concerns and will be redesigned on
  a new stack.
- **Headless composition root** (`src/main.rs`): accepts `--version`; on
  Windows it initialises file logging, takes the named-mutex single-instance
  lock, loads `config.json` (writing defaults on first run), starts the
  embedded kanata engine, spawns the watchdog, installs the auto-repeat filter
  after kanata, and parks. There is no tray/tray-quit path and no runtime
  master-switch toggle: `feature_enabled` is read from the config at startup.
  Editing the config requires a restart.
- **Configuration surface** is `%APPDATA%\enable-touchpad\config.json`;
  logs are `%APPDATA%\enable-touchpad\enable-touchpad.log` (falls back to the
  executable directory when the data directory is unavailable). There is no
  settings GUI in this build.
- **Retained backend logic**: `etp-core` (config model, key allowlist, kanata
  generator, unit tests), `etp-platform` (`Platform` trait, embedded kanata
  engine with loopback TCP control channel, layer monitor, non-Windows
  fallback), `etp-ffi` (touchpad state query, Ctrl+Win+F24 `SendInput` chord,
  auto-repeat filter, named-mutex single-instance guard), and
  `src/watchdog.rs` (deterministic state sync: query official state, tap the
  soft chord only on mismatch; 1.2 s idle cadence; 400 ms settle guard;
  60 s timestamp backoff after repeated failed corrections). The old
  device-verified findings remain valid: never blind-fire the toggle chord,
  install the repeat filter after kanata, hold the named mutex, and inject the
  chord directly with SendInput.
- **Kept icons/logo assets**: `assets/icon.ico` is still embedded by
  `build.rs` as the exe icon resource; `icon_16.png`, `icon_32.png`, the
  original artwork in `assets/src/` and `make_icons.py` remain for the future
  frontend.
- **Workspace kept.** Root package plus `etp-core`, `etp-platform`,
  `etp-ffi` remain a Cargo workspace. The workspace is deliberate: `etp-ffi`
  is the unsafe boundary (the root crate's `unsafe_code = "forbid"` cannot be
  relaxed per-module). Release and test-build jobs still read the package name
  and version from the root `Cargo.toml`. `cargo cyclonedx` emits
  `sbom.cdx.json` at the root plus one file per workspace member; the release
  job uploads the root file, and `.gitignore` covers the per-member copies.
- **Non-Windows builds** compile the stub that prints
  `enable-touchpad: no touchpad backend on this platform (Windows 11 only)`.
  The five-target release matrix continues to ship those stubs; only the
  Windows x86_64 archive contains a working backend. This is documented in
  `docs/release.md`.
- **Dependency refresh**: the new cargo-deny baseline flagged yanked crates
  and new serde_json advisories, so the lockfile was updated to serde_json
  1.0.157, serde 1.0.230, clipboard-win 5.5.0 and pin-project-lite 0.2.19.
  `deny.toml` allows BSL-1.0, LGPL-3.0-only, the deprecated LGPL-3.0 metadata
  identifier and MPL-2.0 from kanata's tree, and waives the unavoidable
  `RUSTSEC-2023-0089` (atomic-polyfill) and `RUSTSEC-2026-0441` (pin-utils)
  unmaintained notices (AGENTS.md §2: no safe upgrade).
- **Release state**: `v0.1.0` is the released baseline. The migration is under
  `## [Unreleased]`; no new tag was cut (agents never tag without an explicit
  human request).
- `just check` and the platform/windows cross-checks are green locally as of
  this migration; GitHub CI has not re-run yet.

## Platform roadmap (planned, not scheduled)

- The only multi-platform adaptation point is `etp-platform/` (`Platform`
  trait). Application code must stay platform-neutral.
- Current backends: `windows` (adapted, verified on Windows 11 with a
  precision touchpad) and `fallback` (non-Windows placeholder).
- **macOS (planned)**: add `etp-platform/src/macos/`. The toggle mechanism
  must be researched first (CGEventTap / IOHID / soft-toggle equivalent); do
  not copy the Windows Ctrl+Win+F24 chord or `etp-ffi` FFI.
- **Linux (planned)**: add `etp-platform/src/linux/`. Candidate directions
  are libinput / uinput / xinput; X11 vs Wayland differences must be validated
  before committing to one.
- Before the first non-Windows backend: generalize the `Platform` trait —
  `start_engine`, `apply_engine_config`, `tap_toggle_chord`, and
  `touchpad_enabled` are currently Windows-shaped. Keep Windows specifics
  inside the `windows` adapter; other platforms get their own FFI leaf crates
  only if they need `unsafe`.
- Each new platform must be verified on real hardware before its README
  status changes to "adapted"; Linux host gates must stay green throughout.

## Decision log (why things are the way they are)

- The template's infrastructure is the source of truth: hooks, CI/CD,
  release, docs mirroring rules and AGENTS.md were updated from
  rust-agents-template rather than preserved from the older template copy.
- The workspace stays layered instead of flattening to the template's
  single-crate layout: `etp-ffi` isolates `unsafe`; domain tests keep running
  on Linux; `etp-platform` stays the single platform-adaptation point.
- The tray/settings/cursor-badge UI was deleted rather than ported. The user
  will reconsider the frontend stack and framework; config is a hand-edited
  JSON file until then.
- The five-target release matrix and GHCR image are kept (template infra) even
  though the project is Windows-only; non-Windows artifacts are documented
  stubs. Revisit when a real non-Windows backend lands.
- Bilingual docs (`docs/*.md` + `docs/*.zh.md`, README pair) are required;
  meta files (`AGENTS.md`, `HANDOFF.md`, `CONTRIBUTING.md`, `SECURITY.md`,
  `CHANGELOG.md`) are English-only.
- `githooks/check-docs` keeps the template's checks, with the image smoke
  string adapted to this binary's non-Windows output.
- cargo deny runs alongside cargo audit on purpose; `cargo outdated` is
  advisory in the scheduled security workflow.
- Release notes come only from CHANGELOG.md; a missing/malformed section fails
  the release by design.
- Commits are free, `v*` tags are deliberate (AGENTS.md §5) — agents never
  tag without an explicit human request.

## Open threads

- **Frontend/tray redesign**: choose the stack/framework and decide how it
  talks to this backend (config editing, runtime master switch, clean quit).
- **No clean quit path**: the headless process has no tray "quit" action. If
  it is killed while the layer key is held, the last soft toggle can leave the
  touchpad on until the next run or a manual toggle. The future frontend
  should own shutdown and send one release toggle when the layer was active.
- **No runtime reload**: `feature_enabled` and bindings are read once at
  startup; editing `config.json` requires restarting the process. The
  platform trait still exposes `apply_engine_config` for a future frontend.
- **Known drag stutter (device report, v0.1.0)**: holding a layer key while
  sliding the touchpad can still stutter; SPI state stays correct during
  holds. Suspected precision-touchpad driver typing guard reacting to physical
  HID auto-repeat, below any user-mode filter. Mitigations: touchpad
  sensitivity → most sensitive, or native press-and-slide. Candidate next
  steps: tap-only click semantics, vendor-tool investigation.
- **SBOM workspace output**: the root `sbom.cdx.json` is the file the release
  uploads; confirm it includes the workspace path crates on the next release
  run.
- MSRV (`rust-version`): deliberately undecided — it tensions with the floating
  stable toolchain; ask before adding one.
- Action pins: SHAs with `# vX` comments; Dependabot tracks those comments —
  merge its bumps to stay current.
- Branch protection on `main` must keep requiring the `full check chain`
  context; that name is produced by the always-running `gate` job.
- Private vulnerability reporting must stay enabled in repo settings.
- The GHCR package is private by default; make it public in package settings
  if the image should be publicly pullable.

## Gotchas

- In this dev container the default `/opt/rust/rustup` is writable and has the
  Windows cross target (`x86_64-pc-windows-msvc`); `~/.rustup` is root-owned
  and target installs there fail. Prefer the default `RUSTUP_HOME`.
- Cross-checking the Windows target on Linux builds without the icon resource
  (winresource cannot find `rc.exe`) and prints a cargo warning; Windows CI
  runners embed it for real.
- `actions/checkout` etc. are SHA-pinned with `# vX` comments; bump via
  Dependabot PRs, or update the SHA and the comment together.
- Renaming anything? Follow docs/using-this-template.md and re-grep for the
  old name afterwards. Note: renaming the package can leave a stale `target/`
  cache that makes `cargo test` fail with `Os { code: 2, NotFound }` (the
  cached test binary still points at the old bin path). `cargo clean -p
  <name>` — or touching the test — fixes it locally; fresh checkouts and CI
  are unaffected.
- Never use `--no-verify` (AGENTS.md §4) and never bypass a gate (§2).
