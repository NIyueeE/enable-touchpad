# enable-touchpad

> Hold `CapsLock` to bring your touchpad back for a moment. Tap it quickly and
> it still toggles Caps Lock normally.

[![CI](https://github.com/NIyueeE/enable-touchpad/actions/workflows/ci.yml/badge.svg)](https://github.com/NIyueeE/enable-touchpad/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)

[English](README.md) | [简体中文](README.zh.md)

`enable-touchpad` is the headless Windows 11 backend for people who keep the
touchpad disabled most of the time but still want it back for a few seconds
when they need it. Holding `CapsLock` enters a touchpad layer, the three
configured keys act as the main mouse buttons, and the touchpad is kept off
whenever the layer is not active.

This repository is the backend-only migration onto the current
[rust-agents-template](https://github.com/NIyueeE/rust-agents-template)
infrastructure. The tray icon, settings window and cursor badge were removed;
the frontend technology and framework are being reconsidered and will be
designed separately.

> **Platform: Windows 11 only.** A precision touchpad is required. Other
> targets compile a stub that reports the missing backend.

## Backend scope

- **Tap/hold `CapsLock`** — a quick tap emits a normal Caps Lock toggle; a
  hold longer than the configured delay enters the touchpad layer.
- **Mouse layer** — while the layer is held, the three configured keys emit
  left, middle and right mouse clicks. Keys outside the layer keep their
  normal behaviour.
- **Touchpad state** — the watchdog keeps the touchpad enabled while the layer
  is held and off otherwise. It queries the official Windows 11
  precision-touchpad state and uses the documented Ctrl+Win+F24 driver hotkey
  only when the state must change.
- **Shared input engine** — kanata runs in-process and owns the tap/hold and
  layer semantics. A low-level keyboard hook suppresses auto-repeats of the
  mouse keys while the layer is active.
- **Compile-time platform seam** — only touchpad control lives in
  `src/touchpad/`. Exactly one implementation is compiled for each target; all
  other logic is platform-neutral.
- **No UI in this build** — there is no tray icon or settings window. The JSON
  file described below is the configuration surface.

## Configuration

`%APPDATA%\enable-touchpad\config.json` is created with defaults on first run:

```json
{
  "hold_delay_ms": 200,
  "left_click_key": "KeyQ",
  "middle_click_key": "KeyW",
  "right_click_key": "KeyE"
}
```

- `hold_delay_ms` is the tap/hold threshold in milliseconds (50–1000).
- The three key fields accept W3C `KeyboardEvent.code` names or the legacy
  short names from older configs. They must be valid, distinct keys;
  `CapsLock` is reserved as the hold key.
- Missing fields take their defaults. Invalid files are logged and replaced
  in memory by the defaults, leaving the file untouched.
- Old `feature_enabled` and `capslock_key` fields are ignored. Restart the
  backend after editing the file.

## Requirements and limits

- Windows 11 and a precision touchpad; the process is normally run as
  administrator so the low-level keyboard hook can be installed.
- The touchpad state query must be available. If it is not, the backend logs
  the condition and the watchdog disables itself instead of blindly toggling.
- The tool relies on the system/driver behaviour bound to the Ctrl+Win+F24
  soft toggle. It never disables or uninstalls a device.
- Linux and macOS artifacts are stubs for the template's cross-platform
  pipeline, not working backends.

## Quick start

```bash
git clone https://github.com/NIyueeE/enable-touchpad.git
cd enable-touchpad

# one-time setup per clone: activate hooks + install missing tools
just setup   # (or manually: git config core.hooksPath githooks)

cargo run
```

On Windows, start it elevated. A quick `CapsLock` tap toggles Caps Lock; hold
it for `hold_delay_ms` to enter the layer, then release it to return to normal
behaviour. The touchpad stays off outside the layer. `enable-touchpad
--version` prints the binary version. Logs go to
`%APPDATA%\enable-touchpad\enable-touchpad.log`.

## Documentation

| Document | Content |
|----------|---------|
| [docs/using-this-template.md](docs/using-this-template.md) | derive a new project: the rename checklist |
| [docs/checks.md](docs/checks.md) | the gates, docs-only path, layered hooks, CI |
| [docs/lint-policy.md](docs/lint-policy.md) | every lint and its level, waiver rules |
| [docs/release.md](docs/release.md) | tag review, then archives, checksums and GHCR image |
| [docs/structure.md](docs/structure.md) | what every file in this repo is for |
| [HANDOFF.md](HANDOFF.md) | agent handoff: current state, decisions, open threads |
| [CONTRIBUTING.md](CONTRIBUTING.md) | how to contribute |
| [SECURITY.md](SECURITY.md) | reporting vulnerabilities |
| [AGENTS.md](AGENTS.md) | rules for AI coding agents (and humans) |

Every page under `docs/` has a `*.zh.md` 简体中文 counterpart; the README pair
is mirrored too. Repository meta files (`AGENTS.md`, `HANDOFF.md`,
`CONTRIBUTING.md`, `SECURITY.md`, `CHANGELOG.md`) are English-only.

## Project notes

Built with the Rust 2024 edition on the stable toolchain
(`rust-toolchain.toml` declares `channel = "stable"`). For local development,
hooks are enabled with `git config core.hooksPath githooks` (or `just setup`),
and the full chain runs with `just check`. The backend is a library
(`src/lib.rs`) with a thin headless binary; platform-specific modules are
selected at compile time with `cfg`. The infrastructure follows the
rust-agents-template: shared CI actions, a five-target release matrix, a
draft-first release with SBOM and attestations, a GHCR image, and the
`just verify` / `just deps` / `just build-release` / `just image` recipes.

## License

Distributed under the MIT OR Apache-2.0 license. See [`LICENSE`](LICENSE) for details.

© 2026 NIyueeE (100502009+NIyueeE@users.noreply.github.com)
