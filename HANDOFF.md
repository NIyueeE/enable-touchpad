# HANDOFF.md — working state for agents

Agent-facing handoff notes. AGENTS.md owns the **rules**; this file owns the
**state**: where the project stands, which decisions were made and why, and
what is still open. Update this file (in the same commit) whenever you change
something the next session needs to know.

## Quick orientation

- What this repo is: `enable-touchpad` — a headless Windows 11 backend that
  briefly enables the precision touchpad while `CapsLock` is held, using an
  embedded kanata engine and a state watchdog. The tray icon and settings
  window are gone; the frontend is being reconsidered.
  Live: https://github.com/NIyueeE/enable-touchpad
- Read order: AGENTS.md (rules) → this file (state) → docs/ (topic pages).
- Local loop: `just setup` (once) → `just check` (local hooks) → commit/push.
  CI/release use the context-free `just verify`, `just build-release` and
  `just deps`; `just image` smoke-tests the static musl image.
- Tests: `just test` (cargo-nextest when installed, otherwise `cargo test`).

## Product goal (fixed)

The complete feature set is small; do not grow it by accident.

1. Holding `CapsLock` longer than the configured delay enters the touchpad
   layer. The layer makes the three configured keys left, middle and right
   mouse buttons. The touchpad must be enabled.
2. When the layer is not active, the touchpad must stay off to avoid
   accidental touches.
3. A quick `CapsLock` tap toggles Caps Lock normally.
4. The hold delay and the three keyboard bindings are configurable.

Everything else (engine hosting, logging, single-instance guard, repeat
filter, release pipeline) is supporting implementation, not a product feature.

## Current state (2026-12-18, `main`)

- **Feature implementation matches the product goal.** `CapsLock` is now a
  kanata `tap-hold-press` action: a short press emits `caps`, while holding
  enters the `mouse` layer. The configured delay is used for both tap-hold
  time arguments. `src/generator.rs` emits the mouse-layer mapping; the old
  layer-inside-CapsLock action is gone.
- **Configuration** is exactly `hold_delay_ms` (50–1000, default 200) plus
  `left_click_key` / `middle_click_key` / `right_click_key`. Defaults are the
  W3C codes `KeyQ`, `KeyW`, `KeyE`. Legacy short names such as `q` are accepted
  and normalized through the same allowlist. Values are validated: keys must be
  bindable and distinct by virtual key. Missing fields use defaults; removed
  fields (`feature_enabled`, `capslock_key`) are ignored, so old configs keep
  loading.
- **The only platform seam is `Touchpad`.** `src/touchpad/mod.rs` defines
  `Touchpad::sync(desired) -> SyncOutcome` plus compile-time platform modules;
  `current()` selects exactly one implementation. Windows uses the official
  `SPI_GETTOUCHPADPARAMETERS` query and the documented Precision Touchpad
  driver hotkey Ctrl+Win+F24. The interface is not a dynamic trait object.
  The old broad `Platform` trait was removed.
- **The workspace was collapsed to two crates**: the root package and
  `etp-ffi` (the only `unsafe` boundary). `etp-core` and `etp-platform` were
  removed; their code now lives in root modules. The root is a library
  (`src/lib.rs`) with a thin headless binary (`src/main.rs`), which keeps a
  future in-process frontend possible.
- **Compile-time platform code**: `src/engine/{mod,windows,unsupported}.rs`
  and `src/touchpad/{mod,windows,unsupported}.rs`; only the target's module
  is compiled. The shared kanata configuration generator and domain behavior
  stay platform-neutral.
- **kanata is retained deliberately.** It is the shared input engine for
  future platforms and already implements the tap/hold and layer semantics.
  It is still a heavy dependency (its crate pulls clap, arboard,
  native-windows-gui, etc. even with default features off) and is
  LGPL-3.0-only; distributing embedded binaries needs the corresponding
  licence compliance/relinking work. Keep the engine behind the `engine`
  module and revisit the dependency choice separately.
- **Windows input details**:
  - The repeat filter is installed **lazily on the first layer event**, from
    the layer-monitor thread. That guarantees kanata's hook was installed
    first, so the filter is the junior hook and sees repeats first. It runs on
    its own message-pumping thread; the headless main thread no longer has a
    UI message loop. Do not move it back to the main thread or install it
    before kanata starts.
  - The repeat-filter key list comes from the three configured bindings.
  - Single-instance protection is now a portable OS file lock
    (`src/instance.rs`), not a Win32 named mutex. `etp-ffi` no longer owns it.
  - `SendInput`/`MapVirtualKeyW`/low-level hook declarations use
    `windows-sys`; the only manually mirrored structure left is
    `TOUCHPAD_PARAMETERS_V1` with its 44-byte compile-time assertion.
- **Touchpad control** is strictly state-checked. If the state query is
  unavailable (or no precision touchpad is present), `sync` returns
  `Unsupported`, the watchdog logs once and disables itself rather than
  blindly toggling. The Windows 11 `TOUCHPAD_PARAMETERS_V1` documentation
  lists Windows 11 24H2 as the minimum; verify the intended minimum build
  before advertising broad Windows 11 support.
- **Watchdog**: desired state is just `layer_active`; the old `feature_enabled`
  master-switch/managed split is gone. It enforces off at startup immediately,
  uses the 400 ms settle guard after a correction and backs off idle retries
  for 60 s after three failed corrections. Layer transitions bypass the idle
  backoff.
- **Icons/logo assets retained**: `assets/icon.ico` is still embedded by
  `build.rs`; `icon_16.png`, `icon_32.png`, original artwork and
  `make_icons.py` remain for the future frontend.
- **Infrastructure** still follows rust-agents-template: shared composite
  actions, five-target release matrix, draft-first release with SBOM and
  attestations, GHCR image, docs-only path, pre-tag review, weekly security
  workflow, tuned release profile and Containerfile.
- **Release state**: `v0.1.0` is the released baseline. This backend redesign
  is under `## [Unreleased]`; no new tag was cut (agents never tag without an
  explicit human request).
- **Verification**: `just verify`, `just deps`, `just build-release`,
  `just image`, Linux tests and a Windows-target clippy cross-check are green.
  The generated kanata config was validated with `kanata --check`. No
  real-device test of the new tap/hold timing was possible in this session.

## Platform roadmap (planned, not scheduled)

- The only multi-platform seam is `src/touchpad/`; each target compiles
  exactly one implementation. Add a new platform by adding a target module
  and selecting it in `touchpad::current()`.
- Current backends: `windows` (adapted for Windows 11 with a precision
  touchpad) and `unsupported` (other targets).
- **macOS (planned)**: add a touchpad implementation (research the toggle
  mechanism first; do not copy the Windows chord or `etp-ffi`). The shared
  kanata engine may cover input capture there.
- **Linux (planned)**: one implementation per desktop environment/toggle
  mechanism (GNOME `gsettings`, KDE D-Bus, libinput/xinput, ...) selected at
  compile time or by a per-platform factory. Keep the core free of
  environment names.
- Before the first non-Windows input backend: the engine's Windows embedding
  is still target-gated. Keep the public `LayerEvent` boundary stable.

## Decision log (why things are the way they are)

- The product boundary is the four points above; the master switch and the
  layer-internal CapsLock action were removed instead of kept.
- The narrow `Touchpad::sync(desired)` abstraction was chosen over
  `state()`/`set_enabled()`: platforms that can only toggle must be able to
  hide their toggle-only quirk. No dynamic dispatch; platform modules and
  `current()` are selected at compile time.
- The state query is required; the legacy blind-toggle fallback was removed
  because it cannot satisfy "touchpad stays off outside the layer".
- Compile-time platform modules and their target-only dependencies are
  deliberate; do not reintroduce a catch-all `Platform` trait.
- `kanata` is kept for multi-platform input semantics; its dependency and
  LGPL cost is an accepted temporary trade-off, not an accident.
- The root is a library with a headless binary to keep a future in-process
  frontend possible.
- Bilingual docs (`docs/*.md` + `docs/*.zh.md`, README pair) are required;
  meta files are English-only.
- cargo deny runs alongside cargo audit; `cargo outdated` is advisory in the
  scheduled security workflow.
- Release notes come only from CHANGELOG.md; commits are free, `v*` tags are
  deliberate (AGENTS.md §5).

## Open threads

- **Frontend/tray redesign**: choose the stack/framework and decide how it
  talks to this library/backend (config editing, runtime changes, clean quit).
- **No clean shutdown path**: the headless binary has no graceful exit; if it
  is killed while the layer is active, the touchpad can stay on. A future
  frontend or a signal handler should release the layer before exit.
- **No runtime config reload**: bindings/delay are read at startup; editing
  `config.json` requires a restart. `apply_engine_config` was removed with
  the old platform trait.
- **Real-device verification of tap/hold** is pending. The generator output
  passes `kanata --check`, and the delay semantics use
  `tap-hold-press`; confirm on the Windows 11 device that a quick tap toggles
  Caps Lock and a hold enters the layer at the configured threshold.
- **Known drag stutter (device report, v0.1.0)**: holding a layer key while
  sliding the touchpad can still stutter; SPI state stays correct during
  holds. Suspected precision-touchpad driver typing guard reacting to physical
  HID auto-repeat, below any user-mode filter. The repeat filter removes
  kanata's own re-injections. Candidate next steps: tap-only click semantics,
  vendor-tool investigation.
- **LGPL/kanata distribution**: release archives still do not include kanata
  source or relinkable objects. Decide whether to comply explicitly, stop
  distributing embedded binaries, or replace the engine later.
- **Windows 11 minimum build**: `TOUCHPAD_PARAMETERS_V1` docs list 24H2; the
  README currently says Windows 11. Settle the supported minimum before a
  release.
- MSRV (`rust-version`): deliberately undecided — it tensions with the floating
  stable toolchain; ask before adding one.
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
- The repeat filter's `install()` must stay after kanata's hook and on a
  message-pumping thread. The old headless main-thread install would not have
  delivered callbacks.
- `tap-hold-press` is the chosen variant: another key press while `CapsLock`
  is held activates the hold action immediately. Do not switch to plain
  `tap-hold` without checking that mouse keys pressed before the timeout would
  type instead of click.
- `actions/checkout` etc. are SHA-pinned with `# vX` comments; bump via
  Dependabot PRs, or update the SHA and the comment together.
- Renaming anything? Follow docs/using-this-template.md and re-grep for the
  old name afterwards. Note: renaming the package can leave a stale `target/`
  cache that makes `cargo test` fail with `Os { code: 2, NotFound }` (the
  cached test binary still points at the old bin path). `cargo clean -p
  <name>` — or touching the test — fixes it locally; fresh checkouts and CI
  are unaffected.
- Never use `--no-verify` (AGENTS.md §4) and never bypass a gate (§2).
