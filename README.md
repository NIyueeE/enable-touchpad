# enable-touchpad

> Hold `CapsLock` to bring your touchpad back for a moment. Tap it quickly and
> it still toggles Caps Lock normally.

[![CI](https://github.com/NIyueeE/enable-touchpad/actions/workflows/ci.yml/badge.svg)](https://github.com/NIyueeE/enable-touchpad/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)

[English](README.md) | [简体中文](README.zh.md)

`enable-touchpad` is a small Windows 11 tray app for people who keep their
touchpad off most of the time but still want it back for a few seconds. Holding
`CapsLock` enters a touchpad layer, three configured keys become the mouse
buttons, and the touchpad stays off when the layer is not held. A quick tap
still toggles Caps Lock.

> **Platform: Windows 11 only.** A precision touchpad is required. The app
> uses Tauri 2 and WebView2; Linux and macOS build a diagnostic stub.

## What it does

- **Tap or hold `CapsLock`** — tapping emits a normal Caps Lock toggle. Holding
  past the configured delay opens the mouse layer. Keys pressed during the
  hold trigger the hold action immediately instead of typing.
- **Mouse layer** — the three configured keys emit left, middle and right
  clicks while the layer is held. Each physical press emits one mouse-button
  press through a virtual key, so Windows auto-repeat cannot turn a held
  click key into repeated button-down events and drags stay smooth.
- **Focused settings window** — Windows can stop delivering global
  low-level keyboard-hook events while a Chromium/WebView2 window is
  foreground. The settings page handles `CapsLock` and the configured click
  keys while focused, driving the same layer and mouse-button output. The
  fallback restores the OS CapsLock toggle when the layer opens and hands an
  active hold to the global hook path when focus moves away; other windows use
  that path directly. Forwarded click presses and releases are paired across
  layer-status or binding changes so a held mouse button is not stranded.
- **Touchpad ownership** — the watchdog keeps the touchpad enabled while the
  layer is held and off otherwise. It reads the official Windows 11
  precision-touchpad state and only sends the documented Ctrl+Win+F24 toggle
  when a correction is needed. The engine supervisor also polls the current
  layer and turns the touchpad off immediately when the keyboard hook observes
  a `CapsLock` release, then forces a stuck mouse layer to release.
- **Persistent tray master switch** — the tray menu has exactly three items:
  **Enable**, **Settings…**, and **Quit** (in the active UI language).
  Disabling persists across restarts; `CapsLock` returns to Windows behaviour
  and the touchpad is left to the system. The tray icon has distinct paused,
  enabled/idle and mouse-layer-active states, and its tooltip reports the same
  state.
- **Settings that apply live** — the settings window edits the hold delay and
  the three key bindings, plus the interface language. Saving writes
  `config.json` atomically and hot-applies input changes without restarting.
  The status pill follows the tray Enable switch and mouse-layer activity
  live. Closing the window hides it to the tray.
- **Diagnostics** — a copy button beside the status pill (and on the fatal
  screen) copies version, runtime state, settings, log path and the latest log
  lines to the clipboard. Nothing is uploaded automatically; log lines carry
  local RFC 3339 timestamps. The focused-input fallback also writes a bounded
  NDJSON trace to `%APPDATA%\enable-touchpad\enable-touchpad-webview.ndjson`
  with the fallback key codes, state changes and ordered output actions.
- **Safe shutdown** — quitting turns the touchpad off and stops the watchdog,
  even if the layer is held. A second launch focuses the existing window.

## Settings window

The settings window uses Tauri 2, Svelte 5, TypeScript, Vite, and no UI component
library. Svelte fits the size of this UI: stateful but small, with a compact
compiled bundle and first-class TypeScript checking through `svelte-check`.
The window follows the system light/dark theme. It uses Simplified Chinese or
English: the default `auto` follows the Windows display language, and the
language selector in the header can override it. The window captures keys by
pressing them and reports validation, paused, unavailable, and fatal backend
states. Its status pill distinguishes enabled idle from a held mouse layer.

The UI is intentionally concise and technical: a hold delay in milliseconds, a
gauge showing where it sits in the 50–1000 ms range, and three keycaps. It
contains no master switch; the tray owns that state.

## Configuration

`config.json` lives in `%APPDATA%\enable-touchpad\` and is created with these
defaults on first run:

```json
{
  "feature_enabled": true,
  "hold_delay_ms": 200,
  "left_click_key": "KeyQ",
  "middle_click_key": "KeyW",
  "right_click_key": "KeyE",
  "language": "auto"
}
```

- `feature_enabled` is the persisted tray switch. Missing values default to
  `true`; disabling hands the touchpad back to Windows.
- `hold_delay_ms` is the tap/hold threshold in milliseconds (50–1000).
- `language` is `"auto"` (default, follows the Windows display language),
  `"zh"`, or `"en"`. Chinese display languages use Simplified Chinese; every
  other language falls back to English. The light/dark theme follows the
  Windows app theme without a stored override.
- The key fields accept W3C `KeyboardEvent.code` names (e.g. `KeyQ`, `Digit7`,
  `F24`) or the legacy short names. They must be valid, distinct keys;
  `CapsLock` is reserved. Loaded legacy aliases are normalised to their
  canonical W3C codes, so the UI and later saves use one spelling.
- Missing fields take their defaults. Invalid files are logged and replaced in
  memory by defaults, leaving the file untouched. The old `capslock_key` field
  is still ignored.
- Editing the file by hand takes effect on the next start. Prefer the settings
  window or tray for live changes.

## Requirements and limits

- Windows 11 and a precision touchpad. The low-level keyboard hook normally
  requires running the app elevated.
- The touchpad state query must be available. If it is not, the backend logs
  the condition, disables touchpad corrections, and the settings window shows
  an unavailable warning instead of blindly toggling.
- The app relies on the system/driver Ctrl+Win+F24 soft toggle. It never
  disables or uninstalls a device.
- The embedded input engine is kanata; the LGPL distribution obligation is
  still an open release item (see HANDOFF.md).
- Chromium/WebView2 can suppress global low-level keyboard hooks while the
  settings window is focused. The focused page provides a fallback for
  `CapsLock` and the configured click keys. Because that fallback cannot
  intercept the OS CapsLock toggle before Windows applies it, holding
  `CapsLock` briefly toggles the OS state until the layer opens, when the
  fallback toggles it back. If focus leaves the settings window during a hold,
  the layer is handed to kanata's global hook path. A mouse button already held
  by the fallback stays down until the hook sees its key released, and
  `CapsLock` release ends the handoff. That handoff cannot work while focus is
  on another Chromium window, where Windows may still suppress the hook.
- Linux and macOS artifacts are stubs produced for the shared release matrix.

## Quick start

Prerequisites: Rust stable (`channel = "stable"` in `rust-toolchain.toml`),
`just`, Node.js 22.12+, and pnpm 11 (`corepack enable pnpm` works). If your
clone did not come with hooks configured, `just setup` runs
`git config core.hooksPath githooks`.

```bash
git clone https://github.com/NIyueeE/enable-touchpad.git
cd enable-touchpad

just setup   # hooks, cargo tools, and locked frontend dependencies
just run     # build the UI and start the Tauri app
```

On Windows, start it elevated. A quick `CapsLock` tap toggles Caps Lock; hold
it for `hold_delay_ms` to open the layer, then release it to return to normal
behaviour. `just check` runs the full local chain and `just verify` runs the
deterministic CI/release chain. `enable-touchpad --version` prints the version
and exits; use a terminal (or a debug build) to see the output. Logs go to
`%APPDATA%\enable-touchpad\enable-touchpad.log`; the settings copy button
collects its recent lines for support. The structured fallback trace is
`%APPDATA%\enable-touchpad\enable-touchpad-webview.ndjson`.

## Development

The repository is a Cargo workspace:

- `enable-touchpad-backend` at the root — platform-neutral backend library,
  configuration, kanata generator, watchdog and the runtime `Backend` API;
- `etp-ffi` — the only unsafe boundary, Windows touchpad query/chord injection,
  the keyboard exit-chord guard, and the hidden-console guard;
- `app/` — the product package `enable-touchpad`: Tauri tray/settings shell and
  the Svelte UI under `app/ui`.

Platform-specific modules are selected at compile time with `cfg`; the Tauri
dependency exists only on Windows, so the app compiles to a stub elsewhere.
Rust uses the stable toolchain and the 2024 edition. The workspace enables
clippy `all`/`pedantic`, denies `unwrap_used`/`expect_used`/`dbg_macro`, and
forbids `unsafe_code` outside the FFI leaf. The UI uses strict TypeScript,
`eslint` `strictTypeChecked` plus `eslint-plugin-svelte`, `svelte-check`, and
Prettier with no warnings allowed. `just check` and CI enforce both ecosystems.

The focused-WebView2 fallback is covered by a test-only deterministic
virtual-clock simulator in `src/webview_input/sim.rs`: the normal test suite
searches 4,096 generated page/hook/focus/layer/timer sequences and checks
button, layer, handoff and quiescence invariants. The ignored
`simulated_fallback_survives_deeper_fuzzing` test searches 65,536 seeds and
prints a minimized replay on failure.

The infrastructure follows
[rust-agents-template](https://github.com/NIyueeE/rust-agents-template):
layered hooks, five-target release matrix, draft-first releases with SBOM and
attestations, the GHCR image, and the `just verify` / `just deps` /
`just build-release` / `just image` recipes.

## Documentation

| Document | Content |
|----------|---------|
| [docs/using-this-template.md](docs/using-this-template.md) | derive a new project: the rename checklist |
| [docs/checks.md](docs/checks.md) | the gates, docs-only path, layered hooks, CI |
| [docs/lint-policy.md](docs/lint-policy.md) | Rust and frontend lints, waiver rules |
| [docs/release.md](docs/release.md) | tag review, archives, checksums and GHCR image |
| [docs/structure.md](docs/structure.md) | what every file in this repo is for |
| [HANDOFF.md](HANDOFF.md) | agent handoff: current state, decisions, open threads |
| [CONTRIBUTING.md](CONTRIBUTING.md) | how to contribute |
| [SECURITY.md](SECURITY.md) | reporting vulnerabilities |
| [AGENTS.md](AGENTS.md) | rules for AI coding agents (and humans) |

Every page under `docs/` has a `*.zh.md` 简体中文 counterpart; the README pair
is mirrored too. Repository meta files (`AGENTS.md`, `HANDOFF.md`,
`CONTRIBUTING.md`, `SECURITY.md`, `CHANGELOG.md`) are English-only.

## License

Distributed under the MIT OR Apache-2.0 license. See [`LICENSE`](LICENSE) for details.

© 2026 NIyueeE (100502009+NIyueeE@users.noreply.github.com)
