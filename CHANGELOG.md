# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- **Tauri 2 tray app** — a separate product crate with exactly three tray
  items: Enable, Settings, and Quit. Left-clicking the tray icon opens the
  settings window; a second launch focuses the running window. The persisted
  Enable switch controls the whole feature; the tray icon distinguishes paused,
  enabled/idle and mouse-layer-active states. Quit safely releases the touchpad
  and stops the watchdog.
- **Redesigned settings window** — Svelte 5, TypeScript and Vite with no UI
  component library: hold-delay stepper and range gauge, press-to-capture key
  bindings, inline validation, live save, keyboard-accessible controls, and
  paused/unavailable/fatal backend states. Closing the window hides it to the
  tray.
- **Runtime backend API** — `Backend::start`, `status`, `settings`,
  `set_feature_enabled`, `apply_settings` and `shutdown`. Settings persist
  atomically and hot-apply through a confirmed kanata TCP reload without a
  restart. The engine chooses a fresh loopback control port per instance and
  waits for its control channel to come up.
- **Managed watchdog state** — the master switch restores a managed/unmanaged
  policy, with a bounded, settle-aware final off check so disabling while the
  layer is held cannot strand the touchpad on.
- **Live tray and layer state** — `BackendStatus` exposes whether the mouse
  layer is being held. The app polls it for the three tray icon states and
  tooltips, and pushes changed state to the settings window; its status pill
  shows paused, unavailable, active and layer-active states.
- **Bilingual interface** — the tray menu, tooltips and settings window render
  in Simplified Chinese or English. The default follows the Windows display
  language (Chinese variants use Chinese, everything else English); the
  settings header selector can choose System, English or 中文 and saves with the
  other settings. The light/dark palette continues to follow the Windows app
  theme without a stored override.
- **Strict frontend gates** — Node/pnpm setup action, TypeScript strictness
  (`strict`, `noUncheckedIndexedAccess`, `exactOptionalPropertyTypes`),
  ESLint `strictTypeChecked` + `eslint-plugin-svelte`, `svelte-check`,
  Prettier, Vitest, `pnpm audit`, and CI checks for the Windows Tauri code.
- **Windows console guard** — the app gives itself a hidden console before
  kanata's hook starts, avoiding an upstream `AttachConsole` panic when a
  GUI-subsystem build is launched from PowerShell or cmd.
- **Diagnostics report** — a copy icon beside the settings status pill (and a
  Copy diagnostics button on the fatal screen) copies version, state,
  settings, log path and the latest 64 KiB of the log to the clipboard.
  Nothing is uploaded automatically. Log lines now use local RFC 3339
  timestamps so copied reports line up with event times. Focused-WebView2
  fallback events are logged too.
- **Fallback trace and simulation** — each focused-WebView2 fallback worker wake
  appends one bounded NDJSON record with its trigger, exact output reads and
  actions, and state before and after. The trace lives at
  `%APPDATA%\enable-touchpad\enable-touchpad-webview.ndjson` and rotates a
  single `.old` generation at 4 MiB; the low-level hook thread never
  participates. The real state machine is also driven by a deterministic
  virtual-clock simulator over generated page, hook, focus, layer and timer
  interleavings in the test suite, with shrinking to a small replay and a
  coverage check that holds, clicks and focus handoffs were actually reached.
- **Remote Windows skill with Windows-MCP** — fork the MIT-licensed
  `OrayDev/awesun-cli-skill` v1.0.6 (commit `3f54475`) into the project-owned
  `.agents/skills/use-remote-windows/` and make Windows-MCP 0.9.1 the required
  UIA engine. The fork keeps the upstream scenario references and coordinate
  helper, and adds a pinned dependency manifest, a Windows
  `-Mode Check` / `-Mode Install` bootstrap (uv-managed Python 3.14, user-level
  ONLOGON task, canonical transport/auth/tool config), and a local MCP adapter
  with `doctor`, `tools` and `call` for the AweSun-forwarded Windows-MCP
  endpoint. A Linux-side `scripts/bootstrap_remote_windows.py` helper now owns
  preflight, session reuse, file staging, Check capture, forward selection and
  a non-secret state file; the adapter can read that state. The AweSun GUI
  client remains the remote transport. Live sessions reached Windows-MCP 0.8.5
  (missing `ControlStatus`), a manual 0.9.1 instance, and finally the managed
  install: Check reported `ready: true` with pinned 0.9.1, auth config, ONLOGON
  task and telemetry opt-out, and the adapter reported `ready: true` with
  `ControlStatus` and a read-only `Snapshot` succeeding. DSH discovers the
  renamed skill from the repository root without a profile change.

### Changed

- **Remote Windows field notes** — record the observed `awesun-cli` 1.0.9
  constraints: a bound device and host access password are required for `cmd`
  and `forward` (`--fastcode` allows only `desktop`/`file`), `config clean-cache`
  fixes a stale offline display, and the AweSun forward target for
  Windows-MCP used `localhost` rather than `127.0.0.1`. Also pin Python 3.14
  and Windows-MCP 0.9.1 when starting manually so unpinned `uvx` does not
  resolve 0.8.5 and drop `ControlStatus`, and keep `session exec` output small
  or file-based. The adapter's missing-tool hint points at this Python/package
  mismatch.
- **Generic remote-Windows skill** — keep the entry point and references
  project-neutral by moving `enable-touchpad`-specific requirements
  (WebView2, focused-WebView2 trace and hook constraints) into `AGENTS.md`,
  replacing the first-run narrative with a preflight/prepare/install/verify
  contract, and moving live observations into `references/field-notes.md`.
- **Remote Windows human handoff** — the skill now requires an announcement
  before the first injected input and, after verified completion, stops input,
  cleans up transient test UI, restores the prior foreground window when
  practical, and visibly states in the user's language that remote input has
  stopped and desktop control is released. That completion statement is a hard
  barrier: no further injected input until the user asks for more work.
- **Tap/hold `CapsLock`** — a quick tap toggles Caps Lock; holding past
  `hold_delay_ms` opens the mouse layer where the three configured keys emit
  left, middle and right clicks. The switch is back and persisted as
  `feature_enabled`; when off, `CapsLock` and the click keys behave normally
  and the touchpad belongs to Windows.
- **Workspace shape** — the backend is the root library package
  `enable-touchpad-backend`, the product is the Tauri package
  `enable-touchpad` under `app/`, and `etp-ffi` remains the only unsafe
  boundary. Shared metadata and the version live in `[workspace.package]`;
  Tauri dependencies exist only on Windows, so other targets build the app
  stub.
- **Template infrastructure** — shared CI actions, the five-target release
  matrix, draft-first releases with SBOM and attestations, the GHCR image,
  docs-only path, pre-tag review, weekly security checks and the tuned
  release profile. The Windows archive now contains the Tauri app; Linux and
  macOS remain diagnostic stubs.
- **Config and release data** — `feature_enabled` is back in `config.json`;
  `language` selects `auto`, `zh` or `en` (default `auto`), and the old
  `capslock_key` field is still ignored. Release/test-build package and binary
  names come from `app/Cargo.toml`, while the release version is the shared
  workspace version.
- **Input engine and safety** — embedded kanata 1.13.0, a dynamic loopback
  control port, confirmed reload responses, atomic generated-config writes,
  and a layer supervisor that reconciles notifications against periodic
  current-layer queries. Mouse-layer clicks use virtual keys with explicit
  press/release actions, so held-key auto-repeat cannot re-emit
  mouse-button-down events. The exit-chord guard is installed after kanata's
  hook, reads physical chord state instead of carrying a stale bitfield, and
  records event-driven `CapsLock` state for the supervisor.
- **Settings saves** — a language-only save persists and refreshes the tray
  without reloading kanata; input changes still hot-apply through the
  confirmed reload.
- **Localized key labels** — named keys, modifiers and numpad labels follow
  the active interface language; Numpad digits no longer fall back to raw W3C
  codes.
- **Icons and assets** — `assets/icon.ico`, `icon_16.png` and `icon_32.png` now
  feed the Tauri Windows resource, settings window and tray; the previous icon
  resources in the root build script were removed.

### Removed

- The Dioxus desktop settings window, tray icon and menu, main-thread door,
  cursor badge and their dependencies; they are replaced by the Tauri shell.
- The `capslock_key` config field, the broad `Platform` trait, the `etp-core`
  and `etp-platform` crates, the named-mutex instance lock and the legacy
  blind-toggle fallback.
- The root headless binary, root `build.rs` and `tests/cli.rs`; the product
  entry point, icon resource and binary smoke test live in `app/`.

### Fixed

- **Windows-MCP bootstrap Check on an uninstalled target** — `-Mode Check`
  aborted when `schtasks` reported that the ONLOGON task did not exist, so a
  fresh Windows host produced a stack trace instead of its JSON status. The
  task probe now handles a missing task as `false`; a live run on Windows 11
  completed with `ready: false` and the expected dependency details.
- **Windows-MCP bootstrap install and live helper plumbing** — a PowerShell
  native stderr message (`uv python install`: “Python 3.14 is already
  installed”) aborted the first live `-Mode Install` under
  `$ErrorActionPreference = "Stop"`; native calls now capture output without
  terminating. The Linux helper also confirms fresh sessions before using
  them, retries transient `session exec` failures, waits for actual download
  bytes instead of trusting AweSun's `finished`/`wait` state, and falls back
  from `localhost` to `localhost.` when AweSun has stale forward entries.
  The rerun installed the pinned engine, task, config and exclusions, and
  passed Check and adapter `doctor` with `ControlStatus` plus `Snapshot`.
- **AweSun forward reuse after reconnect** — reconnecting an AweSun `forward`
  session restores prior channel mappings as local listeners, while asking
  AweSun to configure one of those same targets again fails with an `exec`
  error even when Windows-MCP is healthy. The bootstrap helper now enumerates
  the AweSun daemon's loopback listeners and probes them for an authenticated
  Windows-MCP `initialize` response before creating a new forward, so a
  disconnected tunnel can be recovered without accumulating aliases. Fresh
  channels use unique ids to avoid stale channel-name collisions.
- **Lost focused-fallback key-ups** — while the settings page was driving a
  click key, the page stopped forwarding its key-up if the backend layer
  status cleared, the saved binding changed, or focus/local state reset
  mid-hold. The synthetic mouse button could then remain down until another
  reset. The routing now remembers each forwarded click press and always
  forwards its key-up while the feature and saved settings are present; the
  pure page bridge has deterministic Vitest race coverage for status,
  binding, blur, disabled and synthetic `CapsLock`-echo transitions.
- **Reload timeouts and failed Enable toggles** — kanata's control server
  records a reload request but does not wake its processing loop, which can be
  blocked on input while idle. The reload client now sends the engine's
  `WakeUp` event after the server acknowledgement, so saving settings and
  toggling Enable finish instead of failing with `kanata did not finish
  reloading its configuration`.
- **Legacy binding casing** — legacy short key names in existing config files
  are normalised to canonical W3C codes (`q` becomes `KeyQ`) when loaded, so
  defaults, legacy bindings and newly captured keys all display the same way.
- **Intermittent stuck layer and rapid re-presses** — the watchdog counted
  every successful touchpad correction as a failure, so normal rapid
  hold/release cycles could trigger a 60 s idle backoff and leave the touchpad
  on after the layer ended. Layer changes now clear correction/backoff state,
  only repeated corrections for the same desired state or actual sync errors
  count, and idle sampling is 250 ms. Turning the touchpad off now uses a
  bounded 2 s failure pause instead of the 60 s on-direction backoff.
  The embedded kanata brings upstream fixes for layer notifications and
  tap-hold re-press handling; the mouse layer emits each click through one
  virtual key press/release pair so hardware auto-repeat no longer causes
  stutter or a second physical click. The engine supervisor checks physical
  `CapsLock` releases observed by the exit guard, reports off immediately when
  a release is observed, and sends a generated virtual-key repair action to
  release a layer that kanata failed to leave. Layer activation never depends
  on `GetAsyncKeyState`; hardware state is logged only as a diagnostic. The
  lock-free secondary hook now only blocks kanata's
  `LControl+Space+Escape` process-exit chord, using `GetAsyncKeyState` rather
  than accumulated key bits.
- **CapsLock hold regression** — a regression could keep `CapsLock` hold from
  entering the layer because the supervisor gated layer state on background
  `GetAsyncKeyState` results. The supervisor now follows the kanata layer
  until the exit-guard hook positively observes a `CapsLock` release. The
  guard installs after a 500 ms startup ordering window with retries while the
  supervisor starts immediately, and forwarding state changes are logged with
  both hook and hardware observations for diagnosis.
- **Focused settings window hold** — Windows can stop dispatching global
  low-level keyboard hooks while a Chromium/WebView2 window is foreground,
  which made the hold fail only while the settings window was focused. The
  focused page now forwards `CapsLock` and the configured click keys to a
  backend fallback that drives the same layer/watchdog state, synthesizes
  mouse buttons directly, restores the CapsLock toggle as soon as the layer
  opens, and hands an active hold to kanata's global hook path when focus moves
  away, ending it on the physical CapsLock release observed by the exit guard.
  A held fallback mouse button stays down across the handoff until the guard
  observes that key released; key-down auto-repeats for the held keys are
  swallowed so kanata does not create duplicate presses. Click keys also work
  in the focused page when the layer was already active from a hold started
  elsewhere. Focus loss before the layer opens and disabling still cancel
  cleanly. A stray `CapsLock` release while focused also repairs a layer that
  started before focus moved to the settings window.
- **Unsafe and waiver surface** — removed the secondary auto-repeat filter and
  release relay, eliminating their shared locks and held-bit state from the
  low-level hook path. Display-language detection now uses `sys-locale`
  instead of a custom FFI call. Remaining `etp-ffi` calls use function-local
  `#[expect(unsafe_code)]` with a reason, so a waiver fails the build once it
  is no longer needed.
- **Dismissible backend errors** — a successful settings save and the dismiss
  action now clear the stored error in Rust, so the error banner does not
  reappear after dismissal or a later save.
- **Compact settings footer** — removed the always-visible closing-to-tray
  sentence and its footer row. Paused/unavailable guidance shares the existing
  message row only when no form feedback is present; the footer is about 27 px
  shorter.
- Updated locked dependencies flagged by cargo-deny: serde_json 1.0.157,
  serde 1.0.230, clipboard-win 5.5.0 and pin-project-lite 0.2.19 clear new
  advisories and yanked-version errors; `log` is updated to 0.4.35.
- **Settings window alignment** — the delay value is centered as a compact
  value/unit pair and baseline-aligned; the pause and touchpad-unavailable
  notices moved into the status pill and footer so the normal layouts fit
  without internal scrolling or a shifting margin.
- **Footer button labels** — the Revert, Save changes and Quit labels now use
  explicit flex centering instead of relying on WebView2's native button
  baseline; they no longer sit against the top edge.
- **Settings window review pass** — custom buttons, inputs and the language
  select opt out of native appearance. The delay steppers disable at the 50 ms
  and 1000 ms bounds, an invalid delay gets an error border and its message in
  the footer row, small text uses a darker secondary color in light mode, and
  the fatal screen scrolls when its content is taller than the window. Inputs
  and error messages can be selected.

## [0.1.0] - 2026-09-05

### Fixed

- **Single-instance guard was bypassable on Windows**: the sentinel was a
  `TcpListener` on a fixed loopback port, but the standard library sets
  `SO_REUSEADDR` for `TcpListener` there — a second process could bind the
  same port and start a second instance. Two engines then processed every
  keystroke (double clicks, doubled toggle chords racing each other),
  which produced device-observed flapping, failed enables and stutter.
  The guard is now a named Win32 mutex held for the process lifetime.
- **Held-key drags stuttered**: holding a layer key (e.g. Q for left
  click) and sliding the touchpad stuttered badly — Windows auto-repeat
  re-delivered the held key's keydowns at ~30 Hz and kanata re-injected
  the mouse-button press for each one, breaking the drag (a *physical*
  mouse button held was smooth, pinning the cause to the synthetic
  repeats). A second low-level keyboard hook — junior to kanata's — now
  eats auto-repeat keydowns of the layer keys while the mouse layer is
  active, so drags are clean; normal typing auto-repeat outside the
  layer is untouched.
- **Toggle delivery**: watchdog corrections travelled through kanata's
  `ActOnFakeKey` TCP command, a path that had never actually fired on real
  hardware (in the blind-chord design the idle corrector was unreachable),
  and visibly no-opped on the device. The chord is now injected directly
  with SendInput — mirroring kanata's proven Windows output byte-for-byte
  (scancodes via `MapVirtualKeyW`, extended-key flag for LWin) — and the
  generated config dropped the unused fake key.
- **Watchdog freeze**: a failed-correction backoff slept the watchdog
  thread for 60 s, freezing layer-event processing (cursor badge stuck on,
  transitions dead). The pause is now a timestamp; the thread keeps
  draining events and layer transitions keep working during backoff.
- **Settings window could not be closed**: showing the window with a raw
  `ShowWindow` desynced tao's internal visibility state, turning the ✕
  hide into a no-op. The door task now uses tao's own
  `set_visible/set_focus` on the main thread (where its thread executor
  runs inline and the state stays coherent). The settings footer was
  also trimmed to user-relevant content (just the log path), and every
  touchpad state check now logs expected vs actual for diagnosis.
- **Log file discoverability**: logging falls back to the executable
  directory when the platform data directory is unavailable (elevated
  sessions can resolve `%APPDATA%` to another profile), and the settings
  footer now shows the active log path.
- **Layer ↔ touchpad state inversion**: the Ctrl+Win+F24 chord is a
  *toggle*, so blind-firing it on layer entry/exit flipped the touchpad
  whenever it was already enabled. The generated kanata config no longer
  fires chords; the watchdog instead queries the official state and taps
  only on a mismatch — at layer entry, layer exit, and idle, in both
  directions (400 ms settle guard replaces the old 1.5 s cooldown).
  Machines without the state query keep the legacy blind tap per
  transition, and the tray-quit tap is query-guarded too.
- **Cursor badge occlusion**: the badge re-asserts the topmost band on
  every reposition, so other windows can no longer cover it
  (`WS_EX_TOPMOST` alone does not always stick).
- Watchdog: the layer-event loop could busy-spin once the engine's
  sender side was gone (`recv_timeout` returns `Disconnected`
  immediately without waiting); that branch now backs off like a
  normal cycle.
- Watchdog: turning the master switch off **while the layer key was
  held** removed the layer before its release tap could fire and left
  the touchpad stranded on with the watchdog unmanaged; switching to
  unmanaged now sends one soft toggle when the official touchpad state
  still reads enabled.
- Layer-key conflicts (one key bound to two actions) are now resolved
  in the documented claim order (左键 → 中键 → 右键 → CapsLock) — the
  previous CapsLock-first check silently swallowed click bindings. A
  duplicate binding is now also flagged inline in the settings UI.
- The kanata control channel (reload / release tap) now times out
  after 3 s instead of being able to freeze the settings window
  indefinitely.
- config.json is written atomically (temp file + rename) so a crash
  cannot corrupt it into a silent reset-to-defaults.
- A second app launch leaves a log entry instead of exiting silently,
  and the stale "app starting" line no longer comes from it.
- Reopening the settings window from the tray now restores a minimized
  window before focusing it, instead of appearing to do nothing.

### Added

- **Tray master switch**: the tray icon is full-colour while the 总开关 is on
  and dimmed while off; **left-clicking the tray icon toggles the
  master switch**, and the right-click menu gained a checkable 总开关
  item next to 打开设置. All tray/window mutations run on the main
  thread through a message-only "door" window in `etp-ffi`, which also
  fixes the settings window silently freezing the app while it was open
  (the tray forwarder previously hopped through tao's blocking
  thread-executor to show the window).
- **Mouse-layer cursor badge**: while the layer key is held, a 16px
  always-on-top click-through overlay pins the designed icon to the
  bottom-right corner of the mouse cursor (DPI-aware via the system
  cursor metrics) and hides the moment the layer exits; quick taps do
  not flash it (150 ms show delay) and nothing survives a process kill.
  Implemented in `etp-ffi` as a layered window (`UpdateLayeredWindow`),
  no webview involved.
- Designed **app icon** (`assets/`): the touchpad artwork is embedded as
  the exe's multi-size icon resource at build time (Explorer/taskbar),
  feeds the tray via the icon resource with the in-process disc kept as
  fallback, and a 32×32 layer decoded at startup drives both the settings
  window/taskbar icon and the title-bar image (replacing the plain dot).
- Tray icon **left click** opens the settings window; tray installation
  failures are logged instead of silently dropped (the tray is the
  settings window's only door).
- Settings window/taskbar icon generated in-process (the same disc as
  the tray icon); the webview context menu is disabled and the window
  is no longer resizable.

### Changed

- Settings UI (Gruvbox v3): card-based layout with keycap-style
  capture buttons, a real toggle switch for the master switch, and
  coloured save-status pills; the palette stacks three elevation steps
  per theme (window → card → keycap, with card shadows and keycap
  gradients) so the layers read distinctly in both light and dark;
  the window is now 440×486 (render verified headless in
  dark/light/capture/conflict states).
- Windows feasibility demo (merged to `main`): a single-exe
  Dioxus desktop app with a tray icon and a small settings window (hidden by
  default) for the mouse-layer key bindings; **kanata v1.11 is embedded as a
  library** (LL-hook keyboard capture, no kernel driver, no separate
  process). Holding CapsLock activates the configurable layer and taps
  Ctrl+Win+F24 on press and on release — the touchpad soft on/off is owned
  by the operating system, the app never disables devices. Config changes
  hot-apply over kanata's TCP `Reload` command; detailed logs go to
  `%APPDATA%\enable-touchpad\enable-touchpad.log`. Compiles for
  `cfg(windows)` only (other targets build a stub).
  **Windows 11 is adapted**: verified on a real Windows 11 device with a
  precision touchpad.
- Layer key bindings are **captured from the keyboard** instead of a fixed
  dropdown: click a row, press any supported key (W3C `KeyboardEvent.code`
  names pass straight into the generated kanata config; `Escape` cancels,
  `CapsLock` remains the fixed layer hold key, duplicates collapse to the
  first claim).
- Touchpad **state watchdog**: while the layer key is not held, the
  official precision-touchpad state (`SPI_GETTOUCHPADPARAMETERS`, Win11+,
  wrapped in the new `etp-ffi` FFI crate) is sampled every ~1.2 s and any
  drift back to "enabled" is corrected with the same soft Ctrl+Win+F24
  chord via kanata's fake-key channel — devices are never touched. With
  the master switch off, the touchpad is left to the system.

### Changed

- Layered architecture for multi-platform porting: `etp-core` (pure
  cross-platform domain logic, unit-tested on every host), `etp-platform`
  (the single platform-adaptation layer: `Platform` trait + Windows adapter
  and non-Windows fallback), and the application binary (UI, tray, watchdog)
  programmed against the platform trait. The former `etp_core` /
  `kanata_embed` / `touchpad_state` binary modules were dissolved into these
  crates. The settings window grew to 440×400 to fit the capture hints and
  footer.
- Project identity: the root package is now **enable-touchpad**; the
  template hello-world binary, its smoke test, and the remaining template
  placeholders were removed or updated.
