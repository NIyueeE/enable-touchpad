# enable-touchpad

> Hold one key to bring your touchpad back for a moment. Release it, and the
> touchpad soft-disables again.

[![CI](https://github.com/NIyueeE/enable-touchpad/actions/workflows/ci.yml/badge.svg)](https://github.com/NIyueeE/enable-touchpad/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)

[English](README.md) | [简体中文](README.zh.md)

`enable-touchpad` is the headless Windows 11 backend for people who keep the
touchpad disabled most of the time but still want it back for a few seconds
when they need it. It embeds kanata as a library, watches the configured
layer key and keeps the official precision-touchpad state in sync with that
key.

This repository is the backend-only migration onto the current
[rust-agents-template](https://github.com/NIyueeE/rust-agents-template)
infrastructure. The tray icon, settings window and cursor badge were removed;
the frontend technology and framework are being reconsidered and will be
designed separately.

> **Platform: Windows 11 only.** A precision touchpad is required. Other
> targets compile a stub that reports the missing backend.

## Backend scope

- **Embedded layer engine** — kanata runs in-process; holding the layer key
  activates the mouse layer, and the soft touchpad toggle is the system's
  Ctrl+Win+F24 chord injected through `SendInput`.
- **State watchdog** — the official touchpad state is sampled and corrected
  with the same soft toggle, so a layer release or an external change cannot
  leave the touchpad in the wrong state. The master switch lives in
  `feature_enabled` and leaves the touchpad to the system when off.
- **Input fixes** — a named-mutex single-instance guard and a second
  low-level keyboard hook that eats layer-key auto-repeats while the mouse
  layer is active.
- **No UI in this build** — there is no tray icon or settings window. The
  JSON file at `%APPDATA%\enable-touchpad\config.json` is the configuration
  surface and is created with defaults on first run. Restart the backend
  after editing it.

## Requirements and limits

- Windows 11 and a precision touchpad; the process is normally run as
  administrator so the low-level keyboard hook can be installed.
- The tool relies on the system/driver behaviour bound to the Ctrl+Win+F24
  soft toggle. It never disables or uninstalls a device.
- If the soft toggle is unavailable on a machine, the backend logs the
  condition and the watchdog stays inert.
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

On Windows, start it elevated. Hold `CapsLock` (default) to enable the
touchpad, release it to soft-disable it again. `enable-touchpad --version`
prints the binary version. Logs go to `%APPDATA%\enable-touchpad\enable-touchpad.log`.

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
and the full chain runs with `just check`. The infrastructure follows the
rust-agents-template: shared CI actions, a five-target release matrix, a
draft-first release with SBOM and attestations, a GHCR image, and the
`just verify` / `just deps` / `just build-release` / `just image` recipes.

## License

Distributed under the MIT OR Apache-2.0 license. See [`LICENSE`](LICENSE) for details.

© 2026 NIyueeE (100502009+NIyueeE@users.noreply.github.com)
