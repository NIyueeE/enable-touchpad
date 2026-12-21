# HANDOFF.md — working state for agents

Agent-facing handoff notes. AGENTS.md owns the **rules**; this file owns the
**state**: where the project stands, which decisions were made and why, and
what is still open. Update this file (in the same commit) whenever you change
something the next session needs to know.

## Quick orientation

- What this repo is: `enable-touchpad` — a Windows 11 tray app that briefly
  enables the precision touchpad while `CapsLock` is held, using an embedded
  kanata engine and a state watchdog. A Tauri 2 shell owns the tray and the
  redesigned settings window.
- Live: https://github.com/NIyueeE/enable-touchpad
- Read order: AGENTS.md (rules) → this file (state) → docs/ (topic pages).
- Local loop: `just setup` → `just check` (local hooks) → commit/push.
  `just run` builds the frontend and starts the app. CI/release use the
  context-free `just verify`, `just build-release` and `just deps`;
  `just image` smoke-tests the stub image.
- Tests: `just test` (builds/tests the frontend, then the Rust workspace).
- Frontend prerequisites: Node.js 22.12+ and pnpm 11 (packageManager pins
  11.28.5).

## Product goal (fixed)

1. Holding `CapsLock` longer than the configured delay enters the touchpad
   layer. The layer makes the three configured keys left, middle and right
   mouse buttons. The touchpad must be enabled.
2. When the layer is not active, the touchpad must stay off to avoid
   accidental touches.
3. A quick `CapsLock` tap toggles Caps Lock normally.
4. The hold delay and the three keyboard bindings are configurable.
5. The tray owns a persisted master switch. When it is off, `CapsLock` behaves
   normally and the touchpad is handed back to Windows.

Everything else (tray mechanics, engine hosting, logging, single-instance
guard, stuck-layer recovery, release pipeline) is supporting implementation.

## Current state (2026-12-21, `main`)

- **Workspace shape**: root package `enable-touchpad-backend` (library),
  `etp-ffi` (Windows-only FFI), and product package `enable-touchpad` under
  `app/` (Tauri app, Windows-only Tauri dependencies, stub on other targets).
  Metadata and the version live in `[workspace.package]`; both Rust packages
  inherit them. The app binary is enabled by the package name.
- **Backend API**: `src/backend.rs` exposes `Backend::start`, `status`,
  `settings`, `set_feature_enabled`, `apply_settings` and idempotent
  `shutdown` (also called from `Drop`). Settings writes are atomic and
  input changes are hot-applied; a language-only save skips the engine reload.
  A failed save rolls the engine back best-effort. The root no longer has a
  binary. `BackendStatus` carries `feature_enabled`, `touchpad_available` and
  `layer_active`.
- **Configuration** is `feature_enabled` (persisted, default true) plus
  `hold_delay_ms` (50–1000, default 200), the three W3C/legacy key fields and
  `language` (`auto` default, `zh` or `en`). `feature_enabled` came back with
  the tray switch; the old `capslock_key` field is still ignored. The old
  `config.json` compatibility behavior is preserved. Legacy short key names
  are canonicalised to W3C codes when loaded, so old configs, defaults and
  captured keys use the same spelling. The file is created with defaults on
  first run and its path is logged when loaded; `load_or_init_at` has a test
  for that first-run write. `Settings` deliberately excludes
  `feature_enabled` so a settings save cannot overwrite the tray's switch.
- **Engine**: Windows-only embedded kanata **1.13.0**. It chooses a fresh
  loopback control port per instance and waits for readiness; it no longer uses
  fixed port 5829. Reloads are sent as
  `{"Reload":{"wait":true,"timeout_ms":3000}}` and confirmed by reading through
  `ReloadResult` (including status/error and timeout handling). The reload
  client sends kanata's `WakeUp` event after the control acknowledgement so the
  idle processing loop performs the reload instead of sleeping on its input
  channel. Generated config writes are atomic. The disabled config maps only
  `CapsLock` to itself.
- **Mouse layer output and recovery**: the enabled config defines virtual keys
  `etp-left`/`etp-middle`/`etp-right` for `mlft`/`mmid`/`mrgt` and maps each
  mouse-layer key to `(multi (on-press press-vkey …) (on-release release-vkey
  …))`. A physical hold therefore emits one mouse-button press and one release;
  Windows auto-repeat produces no keycode outputs for that action and cannot
  re-press the button. `etp-release-layer` is
  `(multi (release-layer mouse) release-all-vkeys)`. `windows-sync-keystates`
  is explicitly `none`; see Gotchas.
- **Layer supervisor**: one persistent loopback connection per engine both
  consumes kanata notifications and sends `RequestCurrentLayerName` every
  50 ms, so a lost notification cannot leave the layer state stale. It reads
  `CapsLock` down/up state observed by the exit-guard hook rather than
  `GetAsyncKeyState`. The effective touchpad state is `feature_enabled &&
  (webview fallback layer || (kanata layer is mouse && the hook has not
  positively observed a CapsLock release))`. Before any hook observation (or
  if hook ordering keeps it from seeing mapped keys), the kanata layer drives
  the touchpad, so a background hardware-query failure cannot block holds.
  If kanata still reports the mouse layer 150 ms after a hook-observed
  release, the supervisor sends `ActOnFakeKey` for `etp-release-layer`
  (retried every 500 ms) and logs the repair. A WebView2 focus handoff reuses
  the same control connection to send `ChangeLayer mouse`/`base` while the
  worker keeps the fallback layer flag set. A dropped connection reports off
  until a fresh query answers. The last effective state is also mirrored in a
  shared flag so the fallback worker can accept click keys while the settings
  window is focused during an external kanata-layer hold. Hardware state is
  logged only as a diagnostic comparison.
- **Focused WebView2 fallback**: Windows can stop delivering `WH_KEYBOARD_LL`
  callbacks while a Chromium/WebView2 window is foreground. The settings page
  installs capture-phase key listeners in the native runtime and forwards
  `CapsLock` and the configured click keys to the `webview_key` command. A
  dedicated worker (`src/webview_input.rs`) runs the same delay/tap-hold state:
  holding `CapsLock` (or pressing a click key while it is held) enters the
  fallback layer and immediately sends one synthetic `CapsLock` tap to restore
  the OS toggle; page echoes of that tap are ignored by count (150 ms cap), and
  a quick tap below the delay leaves the native toggle alone. Click keys
  press/release mouse buttons through `etp-ffi::webview` `SendInput`. The
  worker also accepts click keys from the focused page when kanata's effective
  layer is already active (an external hold whose focus moved into settings)
  instead of requiring its own `CapsLock` state. If focus leaves while a
  fallback hold is active, the worker keeps `caps_down`, keeps its synthesized
  mouse buttons down, arms the exit-guard hook to swallow key-down/repeat
  events for those held click keys until their next key-up, and sets the engine
  handoff flag; the supervisor sends kanata `ChangeLayer mouse`. The worker
  polls the exit guard's per-key key-up counts, releases each mouse button when
  its key is let go, and ends the handoff when the physical `CapsLock` key-up
  counter advances (or the page forwards the release if focus returns), then
  sends `ChangeLayer base`. Focus loss before the layer opens, disabling and
  shutdown cancel and release; binding changes release pressed buttons. A
  stray `CapsLock` key-up without a local hold still sends a repair request.
  While the fallback layer flag is set, the supervisor bypasses the
  hook-release gate and does not run the stuck-layer repair. The fallback is
  disabled in the Vite preview.
- **Fallback simulator and trace**: `FallbackState` now uses worker-relative
  integer milliseconds. Page keys, focus loss and config changes enter through
  `handle_event`, and timeout ticks plus the handoff poll enter through
  `advance`; the Windows worker and the test simulator share those methods and
  `next_wake_ms`. The test-only `src/webview_input/sim.rs` drives the real
  state machine with a virtual clock and generated page, hook, focus,
  effective-layer, config and timer sequences. Its oracle checks mouse-button
  press/release pairing, no duplicate presses, layer/handoff output
  consistency, no swallowed keys outside handoff, no handoff release without
  an observed key release, valid CapsLock restore taps, no feature output
  while disabled, and full release/quiescence after synthetic key-ups. It
  models the two injected `CapsLock` echo events that follow a restore tap.
  The normal test runs 4,096 seeds and asserts coverage counts for holds,
  clicks, handoff starts and handoff-button presses; the ignored
  `simulated_fallback_survives_deeper_fuzzing` test runs 65,536 seeds. A
  failure is shrunk to a short scenario and printed with its seed. The worker
  also writes each real wake to a bounded NDJSON trace
  (`enable-touchpad-webview.ndjson`, 4 MiB active plus one `.old` generation)
  with the trigger, ordered reads/effects and full before/after state; write
  failure disables tracing without stopping the fallback. Trace I/O happens
  only on the worker thread, never in the exit-guard callback.
- **Exit guard**: the only low-level keyboard hook is a lock-free, allocation-free
  callback installed by a dedicated installer thread 500 ms after engine
  readiness (LL hooks run newest-first, so it runs before kanata's hook). It
  blocks the key-down that completes kanata's hard-coded
  `LControl+Space+Escape` chord, because the non-GUI build calls
  `process::exit`, and atomically records `CapsLock` down/up events for the
  supervisor plus a monotonic physical `CapsLock` key-up count (used to end a
  focused-WebView2 handoff even when the hook missed the key-down). It also
  keeps per-virtual-key physical key-up counts and an armable
  swallow-key-down-until-key-up flag for fallback handoff: swallowed
  key-down/repeats return 1, while the key-up is counted, disarmed and passed
  through so the OS does not see a stuck key. Chord checks use
  `GetAsyncKeyState`, so stale tracked bits cannot leave Escape blocked. The
  hook callback still performs no logging, locking or injection.
  The 500 ms ordering delay is best-effort because kanata exposes no
  hook-readiness signal; installation retries every 2 s if it fails, while
  the layer supervisor starts immediately. The tray Quit remains the
  supported exit.
- **Watchdog**: restored `managed` state. Enabling enforces off; disabling
  does a bounded, settle-aware final off check before unmanaging. The
  sync lock prevents a stale layer event from racing unmanage. The watchdog
  can be stopped and joined. Idle sampling is 250 ms. A layer change clears
  correction/backoff state, and `Corrected` only advances the 60 s failure
  backoff when the same desired state is corrected again without an `InSync`
  reset; normal alternating hold/release corrections do not trigger a backoff.
  The on-direction failure backoff remains 60 s (safe: touchpad off), while
  the off direction pauses for only 2 s, so an unreachable "off" cannot leave
  the touchpad on for a minute.
- **Tray/app**: three items only — Enable (checkable), Settings…, Quit — with
  a separator before Quit. Left-clicking the tray icon opens settings.
  Second launch uses the Tauri single-instance plugin and focuses the window.
  Launch shows the settings window; closing hides it. The UI is Simplified
  Chinese or English; language defaults to the Windows display language
  (`auto`) and can be overridden in the settings header. The tray menu labels
  (Enable / 启用, Settings… / 设置…, Quit / 退出) and tooltip follow the saved
  language; the light/dark theme follows Windows without an override. The tray
  icon has paused (slashed), enabled/idle and mouse-layer-active (green)
  states; tooltips report backend unavailable / paused / touchpad unavailable
  / mouse layer active / active in the active language. A 100 ms status
  monitor updates the tray icon and tooltip and emits `backend-status` only
  when the signal changes. The `published` guard is held across snapshot, tray
  update and emit so a poll cannot overwrite a finished worker update and
  re-disable Enable. A startup backend failure still leaves a tray and shows
  the error window.
- **Tauri commands**: `editor_state`, `save_settings`, `clear_backend_error`,
  `copy_diagnostics`, `webview_key`, `quit_app`. `webview_key` forwards
  focused-page key events to the fallback; `WindowEvent::Focused(false)`
  signals focus loss so the worker can hand off an active hold or cancel a
  pending one. `copy_diagnostics` builds version, status, settings, log path
  and the latest 64 KiB of the log, then puts it on the clipboard via
  `arboard`; nothing is uploaded. Backend
  status (including `layer_active`) is pushed to the window as the
  `backend-status` event; `editor_state` also returns `system_language` and
  `save_settings` refreshes native tray labels. Capability
  `app/capabilities/settings.json` only grants `core:event:default`; custom app
  commands are not under an app ACL manifest.
- **Frontend**: `app/ui` uses Svelte 5 (runes), TypeScript 6.0.3, Vite 8,
  Vitest, ESLint 10 with `typescript-eslint` `strictTypeChecked` +
  `stylisticTypeChecked`, `eslint-plugin-svelte` recommended, `svelte-check`
  strict (`--fail-on-warnings`), Prettier. TypeScript is pinned below 6.1
  because typescript-eslint 8.76 declares `<6.1.0`; the latest npm TS 7 is
  not supported. No UI component library. `app/ui/src/lib/preview.ts` is a
  dev-only browser fallback for design work; production builds always invoke
  Tauri. UI copy lives in `app/ui/src/lib/i18n.ts` (`en` and `zh` catalogs);
  `App.svelte` resolves the draft language against `systemLanguage`, updates
  `<html lang>`, and previews language changes before Save. Named key labels
  (modifiers, Space, Page Up/Down, numpad, etc.) are localized in the same
  catalogs; `Numpad0`–`Numpad9` now render as `Num 0` / `小键盘 0`. In the real
  Tauri runtime `App.svelte` also registers capture-phase keydown/keyup/blur
  listeners and delegates their decisions to the pure
  `app/ui/src/lib/keyBridge.ts` (`WebviewKeyBridge`). The bridge owns local
  `CapsLock` hold/synthetic-echo state, DOM suppression and the set of click
  keys already forwarded down. A forwarded click key-up is still sent when
  layer status clears or bindings change while it is held; blur, disabling and
  unloading reset the set. `App.svelte` only applies `suppress` and reports
  non-null events, and the native bridge check keeps the Vite preview inert.
- **Settings design**: a 76px centered hold-delay input with a baseline-aligned
  `ms` unit, ±10 ms stepper disabled at the 50/1000 ms bounds and a range gauge,
  three click bindings captured by pressing a key, Esc cancels, inline
  duplicate/unsupported-key errors, save applies live, pause/unavailable
  guidance reuses the footer message row only when form feedback is empty, and
  a fatal error screen with Copy diagnostics and Quit. A 28px copy diagnostics
  button sits beside the status pill. The always-present closing-to-tray sentence
  and footer-note row are gone. Invalid delay text gets an error border with
  its message in the footer message row. The window is
  464×640 with no master switch by design. Its status pill shows Paused,
  Unavailable, Active or Layer active and follows tray toggles and holds live.
  A compact language select in the header (System / English / 中文, 76px) sits
  beside the tagline; it is part of the Settings transaction, so Revert
  restores the saved language and language-only saves avoid a kanata reload.
  The theme follows the system light/dark preference via
  `prefers-color-scheme`; there is no persisted theme override.
- **Canvas/energy**: the previous Dioxus shell, cursor badge and main-thread
  door are gone. Tauri's built-in tray/menu APIs replace them; no custom tray
  abstraction. The settings window's close-to-tray behavior is Rust-side.
- **Build behavior**: Tauri dependencies are compiled only on Windows. On
  Linux/macOS the app is a stub. The Windows app manifest/icon comes from
  `app/tauri.conf.json` (`../assets/icon.ico`, `icon_16.png`, `icon_32.png`).
  The old root `build.rs` and winresource dependency were removed.
- **Kanata console workaround**: `etp-ffi::console::claim_hidden_console` is
  called before engine startup. A GUI-subsystem process with no console gets
  a hidden one, forcing kanata's `AttachConsole(ATTACH_PARENT_PROCESS)` call to
  fail (the branch kanata handles) instead of panicking when launched from a
  terminal. It returns `false` if it cannot establish a console; engine
  startup then fails with a visible backend error instead of risking a panic on
  the engine thread. Verify this remains after future kanata upgrades.
- **Infrastructure**: shared composite actions (`rust-setup`, `frontend-setup`,
  `rust-gates`), five-target release matrix, draft-first release with SBOM and
  attestations, GHCR image, docs-only path, pre-tag review, weekly security
  workflow, tuned release profile and Containerfile. The Windows release
  archive is now the Tauri app; Linux/macOS archives are stubs.
- **Frontend gates**: `just verify` runs `pnpm --dir app/ui run check`,
  `pnpm --dir app/ui run build`, `pnpm --dir app/ui run test` and workspace
  Rust clippy/tests. Pre-commit runs the frontend check/build. Pre-push runs
  npm audit/frontend tests plus cargo audit/deny/tests. `just deps` also runs
  `pnpm --dir app/ui audit --audit-level high`. `just freshness` checks both
  ecosystems. CI has a dedicated frontend setup action; Windows platform tests
  build the frontend and run strict workspace clippy before `cargo test`.
- **Docs-only path**: only markdown and `docs/**` take the two-gate shortcut.
  `assets/**` is no longer docs-only because the app uses assets at build and
  runtime.
- **Project-local remote Windows skill**: `.agents/skills/use-remote-windows/`
  is a project-owned fork of `OrayDev/awesun-cli-skill` v1.0.6 (upstream
  commit `3f54475aef189a013822e2600368de2325ea3542`, MIT), renamed from
  `awesun-cli`. Windows-MCP 0.9.1 is now the required UIA engine; AweSun
  remains the transport. The generic entry point owns the bootstrap contract;
  `scripts/bootstrap_remote_windows.py` handles preflight, session reuse, file
  staging, Check capture, forward selection and a non-secret state file;
  `scripts/remote_windows.py` is the state-aware MCP adapter. The fork also
  adds `windows/requirements.json`, `windows/bootstrap.ps1`, offline adapter
  and helper tests, and the `windows-mcp.md`, `remote-windows-guide.md` and
  `field-notes.md` references. `enable-touchpad`-specific WebView2, trace and
  hook constraints moved into `AGENTS.md` §8. DSH scans
  `<projectRoot>/.agents/skills`, so the renamed skill appears in the live
  catalog without a profile change. The helper ran `-Mode Install` live; the
  pinned managed profile reached Check `ready:true` and adapter `doctor
  ready:true` with `ControlStatus` and a read-only `Snapshot`. The skill also
  requires an explicit human handoff: announce before the first injected
  input, and after verified completion stop input, restore the prior
  foreground when practical and state that input has stopped and desktop
  control is released. No further injected input follows until a new user
  request. No credentials or tokens are stored in the repository.
- **Verification (2026-12-21, Windows-MCP dependency)**: `just fmt` and
  `just check` passed after the dependency change (docs gate, frontend
  check/build and 23 tests, strict Rust clippy, cargo audit/deny, and 56
  backend tests plus the CLI smoke test). The local adapter tests passed (14
  cases covering unit behavior, bearer-authenticated mock-MCP `doctor` and
  `call`, and a wrong-key failure); `ruff check` and format checks passed;
  `windows/bootstrap.ps1` parsed in PowerShell 7.7.1 with invariant
  globalization; `windows/requirements.json` parsed; and DSH loaded the updated
  `use-remote-windows` skill from the project path. The next bullets record the
  live Windows sessions.
- **Live Windows validation (2026-12-21, passes 1–2)**: with the device bound
  and a host access password configured, `--remote-id` opened `cmd`, `file`
  and `forward` sessions and the adapter connected through an AweSun forward
  tunnel. Pass 1 ran Windows-MCP 0.8.5 from the unpinned `uvx windows-mcp
  serve` cache on Python 3.13.9: `ControlStatus` was absent, so the adapter
  correctly reported `ready: false`, but a read-only `Snapshot` succeeded.
  After uv's default Python was raised to 3.14, pass 2 verified the cache
  contained `windows_mcp-0.9.1.dist-info`: adapter `doctor` returned `ready:
  true`, and both `ControlStatus` and a read-only `Snapshot` succeeded. The
  instance was still a manual diagnostic start with no auth key, canonical
  config, ONLOGON task or default tool exclusions (`PowerShell` and `Registry`
  were exposed). The bootstrap `-Mode Check` run exposed a Check-mode crash
  when `schtasks` reported the absent task; the missing-task case is now
  handled, and the live Check completed with `ready: false`. `-Mode Install`
  was not yet exercised in that pass. In pass 2, AweSun refused a
  `localhost:8000` forward
  with `exec ... failed` while the server was listening and while
  `localhost:8001` and `localhost:9000` configured; fresh forward sessions and
  a local daemon restart did not clear it. A temporary Windows TCP relay from
  8001 to 8000 reached the 0.9.1 engine. The later managed pass traced the
  refusals to stale AweSun forward entries and used a fresh equivalent loopback
  name.
- **Managed Windows-MCP install and validation (2026-12-21, pass 3)**: the
  manual `uvx` server was stopped and `prepare` returned `install_required`.
  The first helper-launched Install exposed a Windows PowerShell 5.1 hazard:
  an informational `uv python install` stderr message aborted `-Mode Install`
  under `ErrorActionPreference = Stop`. Native-call capture was fixed and the
  rerun succeeded: Check returned `ready:true` with the pinned 0.9.1 uv tool
  install, `windows-mcp.exe`, canonical config, auth key, the user
  `windows-mcp-server` ONLOGON task, listening loopback port, interactive
  session and telemetry opt-out. The helper then hit AweSun's stale forward
  entries for `localhost` and for a previously used `localhost.`; an
  authenticated tunnel configured manually on the equivalent `localhost.` name
  reached the managed server. The adapter reported `ready:true` with
  `ControlStatus`, without `PowerShell`/`Registry`, and a read-only `Snapshot`
  succeeded. The helper now falls back from `localhost` to `localhost.`; if
  both are stale on this target, the remote AweSun forward state still needs a
  reset. Reboot/logoff persistence was not exercised live. The managed task and
  the helper's active sessions/tunnel were left running for follow-up.
- **Reconnect restored-forward validation (2026-12-21)**: after the human
  disconnected every `awesun-cli` session and restarted the Windows-MCP
  service, preflight passed and `prepare`'s Check reported `ready:true` with
  Windows-MCP 0.9.1 and `server_listening:true`. `forward config` for both
  `localhost` and `localhost.` still failed because a new forward session had
  restored the earlier channel mappings as local `awesun-cli` listeners;
  reconfiguring those targets is rejected. The helper now enumerates
  daemon-owned loopback listeners and probes each with an authenticated MCP
  `initialize`, reusing a working port (`source: restored`) before creating a
  uniquely named fresh channel. Live `prepare` returned `forward_ready:true`,
  adapter `doctor` returned `ready:true` with `ControlStatus`, and a read-only
  `Snapshot` succeeded. No remote AweSun state reset was needed. Helper tests
  now cover restored-listener reuse and listener filtering.
- **Clean-state bootstrap and action-loop validation (2026-12-21)**: the
  managed Windows-MCP process tree was stopped, all AweSun sessions were
  disconnected, and the helper state and cached auth config were removed while
  the installed uv tool, task and target config remained. A fresh
  `preflight --remote-id` passed; `prepare` returned `check_ready:false` with
  `next_action:install_required`; approved `install` restarted Windows-MCP,
  after which Check was `ready:true`, adapter `doctor` was `ready:true`, and a
  read-only `Snapshot` succeeded. The live action loop then launched Notepad3,
  switched it to the foreground, closed it via a label click, and verified
  closure with a fresh Snapshot. It also opened Run with `win+r`, typed a
  marker into the focused edit field with exact readback, verified the value
  in a fresh Snapshot, closed Run with Escape, and restored Edge via its
  taskbar button after the transient dialog left no active foreground window.
  No file was saved and no input ran against a foreground game.
- **Verification (2026-12-21, remote-Windows bootstrap)**: Python
  `ruff format --check` and `ruff check` passed for the helper, adapter and
  tests; 18 adapter tests and 10 bootstrap-helper tests passed;
  `bootstrap.ps1` parsed under PowerShell 7.7.1 and its Check/Install paths ran
  live, including the initial native-stderr install failure and the successful
  rerun; `just fmt` and `just check` passed (docs gate, frontend check/build and
  23 tests, strict clippy, cargo audit/deny, and 56 backend tests plus the CLI
  smoke test). The Python adapter/helper tests are not wired into `just check`
  and were run explicitly.
- **Verification (2026-12-21, first feedback-loop layer)**: `just verify` and
  `just check` passed on Linux (23 frontend tests including the new key-bridge
  race cases, 56 backend tests plus the CLI smoke test, strict Rust clippy,
  frontend check/build and the docs gate). The ignored 65,536-seed fallback
  simulation passed in about 2.1 s, and Windows-target strict workspace clippy
  passed with `RUSTUP_HOME=/opt/rust/rustup` and `llvm-rc` on PATH after
  building the frontend. No real Windows interaction was available here; the
  page-side bridge and low-level hook behavior still need the interactive
  Windows rig (see Open threads). The previously vendored `awesun-cli` skill was
  discovered live in the DSH catalog and loaded from the project path; its
  coordinate helper passed a smoke test, and `just verify`/`just check`
  remained green after the addition. No release tag was created.
- **Verification history (earlier passes)**: `just verify` passed (Linux, 2026-12-19;
  16 frontend tests, 46 backend tests plus the CLI smoke test, strict clippy and
  frontend check/build); `just check` passed end to end (fast and heavy hooks);
  `just deps` passed (cargo audit/deny and pnpm audit clean; cargo deny reports
  duplicate-version warnings); `just build-release` passed (Linux stub),
  `just image` built and smoke-tested, `actionlint`, shellcheck and the
  docs-gate self-test passed. A Windows-target
  `cargo clippy --workspace --all-targets -- -D warnings` passed with
  `RUSTUP_HOME=/opt/rust/rustup` and `llvm-rc` on PATH after installing
  `llvm-19` (resource compiler is needed only for cross-check).
  The focused-WebView2 fallback changes passed `just verify`, `just check` and
  the Windows-target strict clippy after building the frontend; real Windows
  testing of that fallback is still pending (see Open threads).
  The UI review pass was checked in the Vite preview for the active, paused,
  unavailable, backend-error, fatal, duplicate-key, boundary and invalid-delay
  states; the layer/status pass rechecked active, paused and layer-active at
  the 464×640 window size and the layer pill fits without scrolling. The
  language pass checked English and Chinese (`&lang=zh`, and the header
  selector previewing and saving in the preview backend) for active, paused,
  unavailable, layer-active and error states at 464×640; the normal states fit
  without scrolling, while the backend-error banner still causes content
  scrolling. The compact-footer pass confirmed the normal state has no footer
  hint, the footer is ~58px (down from ~85px), and paused/unavailable guidance
  fits the message row without growing it. The dev container has no CJK fonts,
  so the preview draws Chinese as missing-glyph boxes; glyph rendering needs
  the Windows test build. The diagnostics pass measured the header copy button
  after the status pill at 464×640 in active, layer-active and unavailable
  states (English and Chinese; widest English layer state ends inside the
  content box) and checked the fatal-screen Copy diagnostics button; the
  preview `copyDiagnostics` mock is intentionally a no-op, so real clipboard
  content still needs the Windows build. The dark-theme tokens were rendered
  by overriding the
  CSS variables in that preview; the normal path follows system
  `prefers-color-scheme`. A Windows test build still needs the visual check,
  and real Windows runtime testing of the reload wakeup, tray Enable, config
  creation, tray icon states, system-language default, language override, theme
  default, virtual-key clicks, CapsLock hold entry, layer-supervisor repair,
  exit guard, diagnostic clipboard content and off-direction watchdog retry is
  still pending; the Windows test build and platform test jobs run in CI after
  the commit is pushed.
- **Release state**: `v0.1.0` is the released baseline. This work is under
  `## [Unreleased]`; no new tag was cut (agents never tag without an explicit
  human request).

## Platform roadmap (planned, not scheduled)

- The only multi-platform seam is `src/touchpad/`; each target compiles
  exactly one implementation. The engine is Windows-only today.
- Current backends: `windows` (Windows 11 precision touchpad) and
  `unsupported` (other targets).
- **macOS (planned)**: add a touchpad implementation only after researching
  the toggle mechanism; do not copy the Windows chord or `etp-ffi`. The Tauri
  app is currently a stub outside Windows.
- **Linux (planned)**: one implementation per desktop environment/mechanism;
  keep the core free of environment names.
- Before the first non-Windows input backend, the engine's Windows embedding
  must be generalized; keep the public `LayerEvent` boundary stable.

## Decision log (why things are the way they are)

- The user chose **Tauri 2** for reliability with this feature set. The UI is
  a separate product package so the backend stays platform-neutral; Tauri
  dependencies are Windows-only.
- **Svelte 5 + TypeScript + Vite** was chosen for a small stateful form with
  a compact bundle and strong existing lint/type-check tooling. No component
  library; the design follows the OS theme. TypeScript is pinned to 6.0.x
  because typescript-eslint does not support TS 7.
- **Rust lint strictness is shared** via `[workspace.lints]`: clippy
  all/pedantic deny, `unwrap_used`/`expect_used`/`dbg_macro` deny,
  `unsafe_code` forbid. `etp-ffi` keeps its own narrow `unsafe_code = "deny"`
  override; each unavoidable Win32 function carries a function-local
  `#[expect(unsafe_code, reason = "…")]` and a safety comment. The expectation
  starts warning if the unsafe call is removed, so waivers cannot go stale.
  The frontend mirrors this with strict TS and strict type-aware ESLint.
- **Enable semantics**: persisted master switch, tray-only control, no switch
  in the settings window. Disabling removes the layer mapping and returns the
  touchpad to Windows; if the layer was held, the watchdog first confirms off.
  Enabling restores the layer and re-arms the watchdog. The engine still runs
  while disabled so re-enabling is instant; true exit is Quit.
- **Tray three items/menu**: Enable checkable, Settings…, Quit; left-click
  opens settings. The window shows on launch; closing hides to the tray. A
  startup failure still shows the error window and leaves a tray.
- **Dynamic control port** avoids colliding with a separately running kanata
  and removes a fixed-port attack surface. The old fixed 5829 internal channel
  is gone.
- **Reload confirmation** is read from `ReloadResult` rather than treating
  the first `Ok` as success. `Engine::start` waits for engine readiness. The
  client also sends a kanata `WakeUp` event after the acknowledgement because
  the TCP server records the request without waking the processing loop.
- **Embedded kanata is 1.13.0** for the upstream fixes that matter to this
  product: layer-change checks inside tick batches, tap-hold re-press queue
  scanning, and virtual-key repeat semantics. The mouse layer uses virtual
  keys instead of direct `mlft`/`mmid`/`mrgt` actions so held-key auto-repeat
  cannot re-emit button downs; this removed the secondary repeat-filter hook
  and its release relay. `windows-sync-keystates` stays explicitly `none`.
  The dependency also brings kanata's gamepad support dependencies.
- **The layer supervisor is authoritative, not just notification-driven**:
  it polls `RequestCurrentLayerName` and follows the kanata layer by default.
  Only a positive `CapsLock` release observed by the exit-guard hook marks
  the layer off; that observation also schedules the generated
  `etp-release-layer` repair if kanata keeps the layer active. This covers
  missing notifications, missed releases, and rapid release/press cycles
  without depending on `GetAsyncKeyState`, which can fail in background
  desktop contexts. Hardware state is recorded only for diagnostics.
- **Diagnostics are local-first**: logs are RFC 3339-timestamped and written
  continuously to `enable-touchpad.log`; the settings copy button (and fatal
  screen) collects state and the log tail onto the clipboard. There is no
  telemetry endpoint and no automatic upload.
- **`feature_enabled` was re-added** after the user requested the tray switch;
  do not remove it again as an accident. `Settings` excludes it.
- **WebView2 focus fallback**: Chromium/WebView2 foreground windows can make
  Windows silently skip `WH_KEYBOARD_LL` callbacks for the whole hook chain.
  Do not diagnose that from missing hook logs alone or rely on reinstalling
  the hook. The focused page forwards keys and the backend drives the layer
  and mouse output, restoring `CapsLock` when the layer opens and handing a
  still-held layer to kanata's `ChangeLayer mouse` when focus leaves. The exit
  guard's physical `CapsLock` key-up count ends the handoff, while held fallback
  mouse buttons stay down until their own key-up counts advance; the hook
  swallows key-down/repeat events for those held click keys until the key-up.
  Page click keys are also accepted when kanata's effective layer is active from
  a hold started outside the settings window. A second Chromium window can
  still suppress the hook, so that handoff is not guaranteed there.
- **Tray and layer feedback**: `BackendStatus` exposes `layer_active`; the app
  polls status every 100 ms (well below tray-icon latency needs) and emits only
  changes. The three images are generated by `assets/make_icons.py`: base
  enabled/idle, slashed paused and green-tinted active layer.
- **Key names are canonical in memory**: `keys::canonical_code` resolves old
  aliases and `AppConfig::from_json` normalises accepted fields before the UI
  sees them; the raw file keeps its old spelling until the next save.
- **`assets/**` is not docs-only** because the icons now feed Tauri resources
  and the tray. Assets changes take the full chain.
- **UI language**: Simplified Chinese and English, with `Settings.language`
  (`auto` default, `zh`, `en`) saved through the same settings transaction as
  the delay and keys. `auto` resolves at startup through the safe
  `sys-locale` crate (Windows preferred UI languages; a primary language of
  `zh` -> Chinese, everything else -> English). Language-only saves skip the
  engine reload. The settings header previews the draft language, while native
  tray labels/tooltips use the persisted language and update on save. The
  light/dark theme follows Windows via CSS `prefers-color-scheme` with no
  stored override.
- **No app ACL manifest**: Tauri custom commands are allowed to local
  windows by default; the only capability grants event listening. Revisit if
  custom-command permissions are added later.

## Open threads

- **Real Windows verification** of the new tray/settings window is pending:
  Tauri compile/link on the Windows runner, tray clicks, persisted Enable,
  close-to-tray, clean Quit, key capture, event updates, and the hidden-console
  workaround (launch from Explorer, PowerShell and cmd). Specifically recheck
  that a setting save and a tray Enable toggle complete instead of timing out,
  that `%APPDATA%\enable-touchpad\config.json` is created on a first run, that
  a legacy `e` binding displays as `E`, that the status pill follows Enable and
  layer state, and that the tray shows the paused, enabled/idle and green
  layer-active icons. Also confirm Windows display language selects Chinese or
  English on first launch, the header override updates the UI and native tray
  after Save, a language-only save does not reload kanata, the system
  light/dark palette is followed, and Microsoft YaHei renders Chinese cleanly.
  Retest rapid hold/release cycles over more than 60 s, rapid CapsLock
  release/re-press after entering the layer, and quick hold/release of the
  click keys. Confirm the layer and touchpad never stay active after CapsLock
  is up, the three mouse keys keep working, and `LControl+Space+Escape` no
  longer terminates the app. Confirm a normal CapsLock hold still enters the
  mouse layer even when the app is in the background, then press the header
  copy-diagnostics button and verify the clipboard contains the version,
  status, settings and recent timestamped log lines. If any intermittent
  failure remains, send that copied report or
  `%APPDATA%\enable-touchpad\enable-touchpad.log` with the action sequence.
  The UI was checked via the Vite preview, not inside WebView2.
- **Focused-WebView2 fallback verification** (added 2026-12-19): on Windows,
  focus the settings window and confirm holding `CapsLock` enters the mouse
  layer, enables the touchpad and logs `webview fallback ...`; the configured
  click keys press/release L/M/R buttons. Confirm a quick tap still toggles
  CapsLock, a hold restores the original CapsLock state when the layer opens,
  and disabling or shutdown cancels the layer and releases held buttons.
  Confirm focus loss before the layer opens cancels it. Confirm focus loss
  after the layer opens hands off instead: click a native window while holding
  `CapsLock`, verify the layer stays active and Q/W/E still click there, then
  hold Q across the focus change and confirm the button stays down until Q is
  released (including past the auto-repeat delay), with no duplicate repeats.
  Release `CapsLock` in that native window and verify the layer ends, the
  touchpad turns off, and there is no net CapsLock toggle. Confirm a hold
  started in another native window keeps its layer when focus moves into
  settings and Q/W/E then click there. Confirm moving focus to another Chromium
  window still exhibits the suppressed-hook limitation. Confirm no global hook
  log lines are required for the focused path, and that a hold started outside
  the settings window still releases if the key is let go after focus moves to
  it. Real Windows hardware testing is still pending.
- **Interactive Windows test rig (next feedback-loop layer)**: the first layer
  (deterministic state-machine simulation, generated invariants and structured
  trace) is in place. The user will provide a Windows machine for the second
  layer; no interactive rig exists in this container. Hosted GitHub runners
  are not a reliable interactive desktop and a self-hosted runner registered
  as a Windows service runs in Session 0, so use a dedicated Windows 11 VM
  with autologon and an interactive runner, or direct remote control. Drive
  keys and pointer input from the hypervisor's virtual USB devices (for
  example QEMU QMP `input-send-event`), not `SendInput`: the exit guard rejects
  `LLKHF_INJECTED`, and a test-only bypass would stop validating the
  production hook path. The harness must observe from outside the app (a
  target window that records `WM_LBUTTONDOWN`/`WM_LBUTTONUP`/`WM_MOUSEMOVE`,
  `GetAsyncKeyState`, foreground window, screenshots) and collect the NDJSON
  trace. Then scenarios can be dispatched and failures downloaded without
  manual testing. The in-VM environment may report the precision touchpad as
  unavailable; keyboard layer, synthesized buttons and focus/hook behavior
  remain testable, while the physical touchpad toggle may still need hardware.
- **Remote Windows-MCP validation (managed profile validated,
  2026-12-21)**: the earlier AweSun MCP route stays parked; no global DSH MCP
  entry was installed and the official Linux GUI client was not installed. The
  bound-device path works and the approved managed install has now been run
  live through the helper: Check and adapter `doctor` both reported
  `ready:true`, `ControlStatus` and a read-only `Snapshot` succeeded, and the
  managed config was authenticated with its task installed and telemetry opted
  out. The generic preflight/prepare/install helper is the supported path.
  Remaining: validate the ONLOGON task across logoff/reboot and cover
  Windows 10, non-admin and non-English targets. Windows-Use remains excluded
  because it embeds another LLM agent.
- **No full engine stop**: `Backend::shutdown` turns the touchpad off and stops
  the watchdog, but kanata's hook threads live until process exit. The Tauri
  Quit path exits immediately after shutdown. If library users need to stay
  alive after shutdown, engine teardown must be designed.
- **No kanata thread supervision**: the built-in `LControl+Space+Escape`
  process-exit chord is now blocked by the app hook, but a panic in an upstream
  kanata processing/notification thread still terminates the process under the
  release `panic = "abort"` profile. A restartable engine would need to
  uninstall hooks and rebuild the embedded stack; not implemented.
- **Exit-guard ordering is best-effort**: kanata exposes no hook-readiness
  signal, so the guard is installed after a 500 ms startup delay and relies on
  the low-level hook chain running newest-first. A machine that takes longer
  than that to enter kanata's hook could leave the emergency chord unblocked
  for that startup window. A deterministic fix would need an upstream hook
  readiness hook or a patched/vendored kanata.
- **Kanata LGPL/kanata distribution**: release archives still do not include
  kanata source or relinkable objects. Decide compliance, stop distributing
  embedded binaries, or replace the engine later.
- **Windows 11 minimum build**: `TOUCHPAD_PARAMETERS_V1` docs list 24H2; the
  README says Windows 11. Settle the supported minimum before a release.
- **No installer/auto-start**: releases are raw binaries; settings are opened
  manually or from the tray. If auto-start is added, add a background-launch
  mode so login does not open the settings window.
- **Real-device timing**: confirm the new hold delay and mouse-layer behavior
  on the Windows device, plus drag stutter and console launch paths.
- **Tauri build portability**: Windows builds need Windows (or a working
  resource compiler for cross-check). The build script deliberately invokes
  `tauri-build` only for a Windows target; Linux/macOS are stubs.
- **iOS/macOS bundle/installer work** is out of scope; `bundle.active` is false
  and only the raw exe is released.
- MSRV (`rust-version`) deliberately undecided; toolchain floats stable.
- Branch protection must keep requiring the `full check chain` context; that
  name is produced by the always-running `gate` job.
- Private vulnerability reporting must stay enabled in repo settings.
- The GHCR package is private by default; make it public in package settings
  if the image should be publicly pullable.
- Cargo audit currently reports 15 advisory warnings from the expanded Tauri
  dependency graph but no blocking vulnerability; cargo deny passes. Revisit
  the ignored advisory list if any becomes a real vulnerability.

## Settings window review notes

These notes come from the settings UI review on 2026-12-18, including the
Windows WebView2 feedback about the footer labels. Recheck them after any UI
change.

- The window is 464×640 CSS pixels. Active, paused, layer-active and
  touchpad-unavailable layouts fit without scrolling; a backend-error banner
  can make the content scroll. Paused/unavailable guidance uses the existing
  footer message row only when there is no form feedback; the normal state has
  no footer hint. The footer is about 58px tall after removing the closing
  sentence row (previously about 85px), so content gains ~27px. A full-width
  notice above the sections would push the content down and make the right
  margin jump when a scrollbar appears. The `Layer active` pill is about 113px
  wide and still fits beside the identity block.
- The language select shares the header tagline row. It is 76px wide and the
  header is 89px tall; with either language, the active, paused, unavailable
  and layer-active layouts still fit the 464×640 window without scrolling.
  Options are localized `System` plus autonyms `English` and `中文`. The
  selector previews the draft language immediately; Save persists it and
  updates the native tray labels/tooltips.
- A 28×28 copy-diagnostics icon button follows the status pill in the header.
  At 464px the widest English state (`LAYER ACTIVE`) still leaves the header
  inside its 408px content width; Chinese is narrower. The button uses
  `title`/`aria-label` and shows `Diagnostics copied…` through the existing
  footer message row. The fatal screen adds a text Copy diagnostics button
  before Quit and reports its result in the footer note.
- Validation errors render in the footer message row instead of below the
  gauge. That row already reserves the button height, so an error does not
  change the content height or start a scrollbar. The input gets an error
  border and points to the message with `aria-describedby`.
- Paused/unavailable guidance shares that message row when validation/success
  feedback is empty. The guidance wraps to at most two lines (still within the
  36px button row), so footer height stays ~58px; unavailable guidance uses the
  warning color.
- Keep the delay value and its unit as one centered group. The input is 76px
  wide inside a label that covers the whole field. A `ch`-based width was
  inconsistent in the Vite preview; the fixed width does not depend on font
  metrics.
- WebView2 does not center text in a fixed-height button the way the Linux
  Vite preview does. `.button` uses `display: inline-flex`, centered items and
  `line-height: 1`; `.step-button`, `.icon-button` and `.keycap` each have
  explicit centering too. The footer labels sat against the top of their 36px
  boxes until `db06e72`.
- Use a Windows test build for the final visual check. The Vite preview covers
  layout and state transitions, but it missed the button alignment bug. The
  preview supports `?preview=paused`, `?preview=unavailable`, `?preview=error`,
  `?preview=layer`, `?preview=fatal`, plus `&lang=zh` or `&lang=en` for the
  normal states.
- The dev container has no CJK fonts, so the Vite preview renders Chinese as
  missing-glyph boxes. Use it for layout/state checks, then verify Chinese
  glyphs in the Windows test build (the CSS stack includes Microsoft YaHei UI,
  PingFang SC and Noto Sans CJK SC after Segoe UI).
- Exercise the active, paused, layer-active, unavailable, error, fatal,
  key-capture, duplicate-key, invalid-delay, saving and language-switch states
  in both languages. At the 50 and 1000 ms bounds the matching stepper is
  disabled. Escape cancels capture. The delay field is reachable by keyboard
  and its whole label focuses the input.
- Custom buttons, inputs and the language select set `appearance: none`, so
  later edits should not depend on native control metrics. Inputs and error
  messages keep `user-select: text` although the page disables selection.
- Light `--faint` is `#637072`. The earlier `#768182` gave the small meta,
  hint and footer text about 3.5 to 3.8:1 contrast. Keep small secondary text
  at 4.5:1 or higher.

## Gotchas

- In this dev container the default `/opt/rust/rustup` is writable and has the
  Windows cross target; `~/.rustup` is root-owned and target installs there
  fail. Use `RUSTUP_HOME=/opt/rust/rustup`.
- Windows-target cross clippy needs an `llvm-rc` on PATH (installed in this
  container as `llvm-rc-19`, symlinked to `/tmp/etp-tools/llvm-rc`). It prints
  "GNU compiler is not supported for this target" warnings but passes.
- Before any Windows `cargo clippy/test` (including the app), the frontend
  must be built: `pnpm --dir app/ui run build` (produces `app/ui/dist`).
  `just` recipes, pre-commit, CI and test-build handle this.
- `cargo test --workspace` on Windows compiles the Tauri app; on Linux/macOS it
  compiles the app stub. A Linux full-check pass does not validate the Tauri
  Rust code. Use the Windows-target clippy check or the Windows CI job.
- Kanata's TCP `Reload` command only sets `live_reload_requested`; while idle,
  the processing loop blocks on its input channel. After the server's `Ok`
  acknowledgement, send `KeyEvent { code: OsCode::KEY_RESERVED, value:
  KeyValue::WakeUp }` through `TcpServer::wakeup_channel`, or waiting for
  `ReloadResult` times out. This was the cause of failed settings saves and
  tray Enable toggles.
- Keep `windows-sync-keystates none` in generated configs. Even in kanata
  1.13, its keycode-based state check cannot clear a held `layer-while-held`
  `LayerModifier` state, and `clear-kanata-and-os-states` can release
  remapped physical layer keys. The layer supervisor repairs stuck layers
  instead.
- Do not map mouse-layer keys directly to `mlft`/`mmid`/`mrgt`, and do not
  remove the `defvirtualkeys` indirection. The virtual-key press/release
  actions are what stop Windows auto-repeat from turning a held key into
  repeated mouse-button-down events without a second filtering hook.
- `LayerSupervisor` follows the kanata layer by default. Only an
  exit-guard hook observation of a `CapsLock` release (`seen && !down`) turns
  the effective layer off, unless the focused-WebView2 fallback layer flag is
  set; this lets a hold work even when background `GetAsyncKeyState` reads
  false or the hook has not observed `CapsLock` yet. If the layer stays
  `mouse` 150 ms after an observed release, the supervisor sends
  `ActOnFakeKey etp-release-layer` (retried every 500 ms). Do not make
  `GetAsyncKeyState` a gate for layer activation again; it is diagnostic-only.
  The supervisor also queries the current layer every 50 ms and consumes
  `LayerChange` notifications on the same control connection.
- Chromium/WebView2 foreground windows can stop Windows from calling any
  `WH_KEYBOARD_LL` hook (both the exit guard and kanata). A failed hold with
  zero new `physical CapsLock` log lines is the expected signature of that
  failure, not proof the key was never pressed. The focused settings page
  forwards `CapsLock` and configured click keys and logs `webview fallback ...`;
  the backend worker injects mouse buttons and sends one synthetic `CapsLock`
  tap when the layer opens to restore the OS toggle (page echoes are ignored
  by count with a 150 ms cap). The initial press still toggles CapsLock until
  the layer opens, because the fallback cannot intercept the toggle before
  Windows applies it. A quick tap never enters the layer and keeps the native
  toggle. If focus leaves while the layer is held, the worker keeps its
  synthesized buttons down and its layer active, arms the exit guard to swallow
  key-down/repeat events for those held click keys until their next key-up, and
  the supervisor sends `ChangeLayer mouse` so kanata maps new Q/W/E presses in
  the new native window. The worker polls the exit guard's per-key key-up
  counts and releases each fallback mouse button when its key is let go; the
  physical `CapsLock` key-up count ends the handoff and sends `ChangeLayer
  base`. Focus loss before the layer opens, disabling and shutdown still cancel
  and release. If the focused page receives click keys while kanata's effective
  layer is already active (a hold started elsewhere), the worker synthesizes
  those buttons even without local `CapsLock` state. A second Chromium
  foreground window can still suppress the hook, so its clicks and final
  release may not be seen. If a focused-page failure logs no `webview_key`
  events at all, check whether the WebView content actually has keyboard focus;
  window focus alone is not proof.
- Keep the `webview_key` Tauri command synchronous; key-down/key-up ordering
  is required, and an async command could reorder events across the runtime.
  Tauri injects `State` by value, hence the function-local `expect` for
  `clippy::needless_pass_by_value`.
- Keep `FallbackState` free of `Instant`, sleeps and FFI: all time enters as
  `now_ms` and all external observations/effects go through `Output`. The
  simulator uses the same `handle_event`/`advance`/`next_wake_ms` paths as the
  worker. After touching focus, handoff, swallow, restore-tap or timer logic,
  run the normal test suite, then
  `cargo test --locked -p enable-touchpad-backend simulated_fallback_survives_deeper_fuzzing -- --ignored --nocapture`
  for 65,536 seeds (about 2 s here). A failure names its seed and prints a
  minimized `Scenario`; add that scenario as a regression test. The simulator
  models injected `CapsLock` echo events after restore taps, so do not remove
  that scheduling without checking the quick-release cases. The worker trace
  is separate from the human log: one JSON line per wake uses `t_ms` relative
  to that worker session, `trigger`, ordered `effects` (including reads), and
  `before`/`after` state. The active file is
  `enable-touchpad-webview.ndjson`; rotation keeps one `.old` file at 4 MiB.
- Keep page-side fallback routing in `app/ui/src/lib/keyBridge.ts`, not inline
  in `App.svelte`. The bridge remembers click keys forwarded down and always
  forwards their key-up while enabled with saved bindings, even if status
  clears or bindings change; `blur`, disable and unload clear the set. Its
  Vitest suite includes deterministic mixed race sequences. A click key-up for
  a remembered press must never require the current layer/status gate.
- `.agents/skills/use-remote-windows/` is a project-owned fork of the upstream
  MIT-licensed skill, not a vendor mirror. Do not overwrite it by recopying
  upstream. Maintain `UPSTREAM.md`, preserve the project's `SKILL.md`,
  `README.md`, `references/`, `windows/requirements.json`,
  `windows/bootstrap.ps1`, `scripts/bootstrap_remote_windows.py`,
  `scripts/remote_windows.py` and `tests/`, and merge upstream reference
  updates deliberately; keep `LICENSE` and its copyright notice. Keep the
  skill generic; `enable-touchpad`-specific remote testing requirements live
  in `AGENTS.md` §8.
  Never add account names, device IDs, passwords, codes or auth keys to the
  skill; the CLI keeps login state outside the repository. The CLI daemon is
  optional and should be stopped after a headless session
  (`awesun-cli stop-daemon`).
- Windows-MCP is a hard dependency for the CUA profile; do not bring back the
  self-written PowerShell UIA helper or treat screenshot-only output as a
  complete CUA task. The package pin is in
  `.agents/skills/use-remote-windows/windows/requirements.json`; bootstrap the
  engine and verify the package version through `uv tool list`. MCP
  `serverInfo.version` is the FastMCP framework version, not the Windows-MCP
  package version. Windows-MCP `Click`/`Type` resolve UIA labels to coordinate
  input rather than invoking UIA patterns directly. A bootstrap `-Mode Install`
  registers a persistent ONLOGON task and must only run with explicit user
  approval.
- `awesun-cli` 1.0.9 permits only `desktop` and `file` with `--fastcode`;
  `cmd` and `forward` need a bound device and its host access password. If the
  device list says offline while the Windows client is online, run
  `awesun-cli config clean-cache` before concluding it is offline.
- AweSun forward to Windows-MCP port 8000 worked with target address
  `localhost` in the first live session; `127.0.0.1:8000` failed with an
  `exec` error even though Windows-MCP bound `127.0.0.1:8000`. Use `localhost`
  then `localhost.` in the forward channel and `127.0.0.1:<local_port>` for the
  Linux adapter. Reconnecting a forward session restores prior channel
  mappings as local listeners, but asking AweSun to reconfigure those targets
  still fails; the helper probes the daemon-owned listeners before creating a
  uniquely named channel. If no restored listener answers and both names fail,
  reset remote forward state rather than inventing more aliases.
- Bare `uvx windows-mcp serve` may select uv's Python 3.13 and resolve
  Windows-MCP 0.8.5 (missing `ControlStatus`). Use the bootstrap or
  `uvx --python 3.14 --from windows-mcp==0.9.1 ...`; a manual uvx instance also
  has no auth key, tool exclusions or persistent task.
- `awesun-cli session exec` showed hangs or lost output with large or slow
  commands (`tasklist`, `netstat`, long PowerShell). Prefer short commands or
  scripts that write results to files and download those through a `file`
  session; reconnect the `cmd` session after a timeout. A fresh session can
  report connected before `session exec` is ready, and a displayed `FAIL` can
  still come with exit code 0. File-transfer state is unreliable for downloads
  (`finished` can precede bytes; `wait` can follow a complete file); download
  consumers must verify the local file rather than trust the state alone.
  Uploads are async, and a local directory upload lands as a named subdirectory
  under the remote parent.
- Install the exit-guard hook after kanata's hook (LL hooks run newest-first).
  A dedicated installer thread waits 500 ms after engine readiness before
  installing it, while the layer supervisor starts immediately. kanata
  exposes no hook-readiness signal, so this is a startup ordering window, not
  a hard guarantee. Keep the callback free of locks, logging, allocation and
  injection: it only updates atomic CapsLock observation, checks physical
  chord keys and calls the hook chain.
- Do not count every `SyncOutcome::Corrected` as a failure. Normal rapid
  hold/release cycles correct the touchpad in both directions; only repeated
  corrections for the same desired state without an `InSync` reset (or actual
  `Err` results) advance backoff. Layer changes and `InSync` clear backoff and
  last-correction state, and the watchdog idle tick is 250 ms so a deferred
  release is rechecked promptly. Backoff is 60 s only for the on direction;
  the off direction uses 2 s so failures cannot leave the touchpad on for a
  minute.
- `Engine::apply_config` updates the supervisor's enabled flag only after
  kanata confirms `ReloadResult`. A failed reload therefore leaves the
  supervisor matching the engine's last accepted configuration.
- The tray PNGs are generated by `assets/make_icons.py` with Pillow. Rebuild
  `icon_32.png`, `icon_off_32.png` and `icon_layer_32.png` together when the
  source artwork changes, and keep the README/docs asset notes in sync.
- Legacy single-letter key aliases in an existing `config.json` are normalised
  in memory when loaded; the same file can still show the old spelling until a
  settings save rewrites it.
- UI language lives in `Settings.language` and `config.json`'s `language`
  field. When adding a settings field, update `SettingsDto`, the frontend
  `SettingsPayload`/`SettingsDraft`, `preview.ts`, `draftFromSettings`,
  `settingsFromDraft` and `isDraftDirty` together.
- `AppState.system_language` is sampled from `sys_locale::get_locale()` at
  startup; a Windows display-language change takes effect on the next launch.
  The light/dark theme stays live via CSS `prefers-color-scheme`. Language
  changes do not alter `backend-status`, so `save_settings` calls
  `update_tray` directly to relabel the native menu and tooltip.
- Logs are opened in append mode and timestamped with local RFC 3339 times at
  `Info` and above. `logging::recent_log_text` reads only the final 64 KiB and
  drops a partial leading line; `copy_diagnostics` uses `arboard` on the
  Windows target. The diagnostics report contains no network call and no
  typed-text log (kanata key events are below `Info`).
- `pnpm/action-setup` is pinned to a dereferenced commit SHA; update action
  pins together with their comments.
- The settings window's close button hides it; only tray Quit (or the fatal
  Quit button) exits. `app.exit` must run after `Backend::shutdown`.
- Tauri custom commands are not in the capability file; if an app ACL manifest
  is added later, add permissions for them to the settings window.
- The frontend preview fallback is enabled only when
  `import.meta.env.DEV && !('__TAURI_INTERNALS__' in window)`. Production
  builds always call Tauri.
- The root package no longer has a binary. `just image` builds the app stub;
  `just build-release` builds `-p enable-touchpad`.
- `just tag` uses the first `^version =` in `Cargo.toml` (the workspace
  version); keep `[workspace.package]` before any explicit dependency-style
  version lines, and never add an explicit app version.
- The generated SBOM must be `app/sbom.cdx.json`, not the root workspace SBOM;
  release uploads it as `sbom.cdx.json`.
- `githooks/docs-only` intentionally excludes `assets/**`; update docs and the
  hook together if that ever changes.
