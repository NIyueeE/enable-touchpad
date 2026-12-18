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
guard, repeat filter, release pipeline) is supporting implementation.

## Current state (2026-12-18, `main`)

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
- **Engine**: Windows-only kanata embedding. It now chooses a fresh loopback
  control port per instance and waits for readiness; it no longer uses fixed
  port 5829. Reloads are sent as `{"Reload":{"wait":true,"timeout_ms":3000}}`
  and confirmed by reading through `ReloadResult` (including status/error and
  timeout handling). The reload client sends kanata's `WakeUp` event after the
  control acknowledgement so the idle processing loop performs the reload
  instead of sleeping on its input channel. Generated config writes are atomic.
  The disabled config maps only `CapsLock` to itself. Repeat-filter keys/pause
  state update only after a reload succeeds, so a failed reload leaves the
  filter matching the previous config. The secondary keyboard hook installs
  lazily after kanata's hook (with a 50 ms startup ordering delay); it blocks
  kanata's hard-coded `LControl+Space+Escape` emergency-exit chord, forwards
  physical CapsLock/layer-key releases to an engine callback, and the engine
  injects a duplicate release into kanata. Layer events are logged
  (`mouse layer active=…`).
  `windows-sync-keystates` is deliberately not enabled; see Gotchas.
- **Watchdog**: restored `managed` state. Enabling enforces off; disabling
  does a bounded, settle-aware final off check before unmanaging. The
  sync lock prevents a stale layer event from racing unmanage. The watchdog
  can be stopped and joined. Idle sampling is 250 ms. A layer change clears
  correction/backoff state, and `Corrected` only advances the 60 s failure
  backoff when the same desired state is corrected again without an `InSync`
  reset; normal alternating hold/release corrections no longer trigger a
  backoff that can leave the touchpad stuck on.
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
  `quit_app`. Backend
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
  catalogs; `Numpad0`–`Numpad9` now render as `Num 0` / `小键盘 0`.
- **Settings design**: a 76px centered hold-delay input with a baseline-aligned
  `ms` unit, ±10 ms stepper disabled at the 50/1000 ms bounds and a range gauge,
  three click bindings captured by pressing a key, Esc cancels, inline
  duplicate/unsupported-key errors, save applies live, pause/unavailable
  guidance reuses the footer message row only when form feedback is empty, and
  a fatal error screen with Quit. The always-present closing-to-tray sentence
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
  terminal. Verify this remains after future kanata upgrades.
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
- **Verification this session**: `just verify` passed (Linux, 2026-12-18;
  16 frontend tests, 29 backend tests plus the CLI smoke test, strict clippy and
  frontend check/build),
  `just check` passed end to end (fast and heavy hooks),
  `just deps` passed (cargo audit reports only allowed warnings; cargo deny
  passes; pnpm audit clean), `just build-release` passed (Linux stub),
  `just image` built and smoke-tested, `actionlint`, shellcheck and the
  docs-gate self-test passed. A Windows-target workspace clippy pass with
  `RUSTUP_HOME=/opt/rust/rustup` passed after installing `llvm-19` and
  symlinking `llvm-rc` (resource compiler is needed only for cross-check).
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
  the Windows test build. The dark-theme tokens were rendered by overriding the
  CSS variables in that preview; the normal path follows system
  `prefers-color-scheme`. A Windows test build still needs the visual check,
  and real Windows runtime testing of the reload wakeup, tray Enable, config
  creation, tray icon states, system-language default, language override, theme
  default and the watchdog/release-relay/exit-guard reliability fixes is still
  pending.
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
  `unsafe_code` forbid. `etp-ffi` keeps the narrow unsafe exception with local
  safety comments. The frontend mirrors this with strict TS and strict
  type-aware ESLint.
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
- **`feature_enabled` was re-added** after the user requested the tray switch;
  do not remove it again as an accident. `Settings` excludes it.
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
  the delay and keys. `auto` resolves at startup through
  `etp-ffi::locale::user_ui_language_id` (`GetUserDefaultUILanguage`; primary
  LANGID `0x04` -> zh, everything else -> en). Language-only saves skip the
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
  Retest rapid hold/release cycles over more than 60 s and confirm the touchpad
  never stays on after release, the three mouse keys keep working, and
  `LControl+Space+Escape` no longer terminates the app. If any intermittent
  failure remains, capture
  `%APPDATA%\enable-touchpad\enable-touchpad.log` with approximate actions and
  times.
  The UI was checked via the Vite preview, not inside WebView2.
- **No full engine stop**: `Backend::shutdown` turns the touchpad off and stops
  the watchdog, but kanata's hook threads live until process exit. The Tauri
  Quit path exits immediately after shutdown. If library users need to stay
  alive after shutdown, engine teardown must be designed.
- **No kanata thread supervision**: the built-in `LControl+Space+Escape`
  process-exit chord is now blocked by the app hook, but a panic in an upstream
  kanata processing/notification thread still terminates the process under the
  release `panic = "abort"` profile. A restartable engine would need to
  uninstall hooks and rebuild the embedded stack; not implemented.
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
- Do not enable `windows-sync-keystates` in kanata 1.11. Its keycode-based
  state check cannot clear a `layer-while-held` state and can release remapped
  physical layer keys; upstream changed the option's default and semantics in
  later releases for this reason. The app's own hook instead blocks kanata's
  `LControl+Space+Escape` process-exit chord (the non-GUI build calls
  `process::exit`) and relays physical releases for CapsLock and the configured
  layer keys back into the processing loop. Keep the hook installed after
  kanata's hook; the 50 ms ordering delay in `start_engine` is intentional.
- The repeat-filter held-bit table is cleared on layer exit and on config key
  changes. A held bit with no keydown for more than two seconds is treated as
  a new press, recovering from a missed key-up instead of eating the next
  click; Windows' longest normal repeat delay is about one second.
- Do not count every `SyncOutcome::Corrected` as a failure. Normal rapid
  hold/release cycles correct the touchpad in both directions; only repeated
  corrections for the same desired state without an `InSync` reset (or actual
  `Err` results) should advance the 60 s idle backoff. Layer changes and
  `InSync` clear backoff and last-correction state, and the watchdog idle tick
  is 250 ms so a deferred release is rechecked promptly.
- `Engine::apply_config` updates repeat-filter keys/pause state only after
  kanata confirms `ReloadResult`. A failed reload therefore leaves the filter
  matching the engine's last accepted configuration.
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
- `AppState.system_language` is sampled from `GetUserDefaultUILanguage` at
  startup; a Windows display-language change takes effect on the next launch.
  The light/dark theme stays live via CSS `prefers-color-scheme`. Language
  changes do not alter `backend-status`, so `save_settings` calls
  `update_tray` directly to relabel the native menu and tooltip.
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
