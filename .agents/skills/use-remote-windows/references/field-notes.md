# Field notes and validation history

Observational material from the reference environment and the current
implementation state. These are not requirements; the contract is in
`../SKILL.md` and the normalized pin is in `../windows/requirements.json`.

## Implementation status

Implemented in this skill:

- `windows/requirements.json` — pinned Windows-MCP version, Python version,
  transport, tools and default exclusions.
- `windows/bootstrap.ps1` — read-only `-Mode Check` and approved `-Mode Install`.
- `scripts/bootstrap_remote_windows.py` — Linux-side preflight/prepare/install
  helper for AweSun sessions, file staging, Check output capture, forwarding
  and the local state file.
- `scripts/remote_windows.py` — local MCP adapter with `doctor`, `tools` and
  `call`; it reads the helper's state via `--state-file` or
  `WINDOWS_MCP_STATE`.
- `tests/` — offline adapter tests, bootstrap-helper tests and mock-MCP
  integration tests.

Validation status:

- The adapter tests cover endpoint/auth/state resolution and a mock MCP server;
  the helper tests cover preflight, cached-offline refresh, session reuse,
  Check parsing, forward fallback and approval gating.
- Live pass 1 reached Windows-MCP 0.8.5 on Python 3.13.9 from unpinned `uvx`;
  it lacked `ControlStatus`, so the adapter correctly reported `ready: false`.
- Live pass 2 reached a manual Windows-MCP 0.9.1 on Python 3.14: adapter
  `doctor` was `ready: true`, and `ControlStatus` plus `Snapshot` succeeded.
  The manual profile still lacked auth, config, an ONLOGON task and the tool
  exclusions.
- The original `-Mode Check` crashed when the ONLOGON task was absent. That
  path was fixed and rerun live; it completed with `ready: false` and the
  expected dependency fields.
- The managed `-Mode Install` path has now run live through the helper on
  Windows 11. It produced `ready: true` with `windows_mcp_installed_version:
  0.9.1`, a `windows-mcp.exe` from the uv tool install, auth configured, the
  `windows-mcp-server` task installed, port 8000 listening and telemetry
  opt-out enabled.
- The adapter then reported `ready: true` with the managed config, the
  required tools including `ControlStatus`, and both `ControlStatus` and a
  read-only `Snapshot` succeeded. The tunnel used an equivalent loopback
  target because AweSun had stale entries for the preferred addresses (see
  below).
- The live action loop passed on the reference target: `App` launched and
  focused an editor, a label-based `Click` closed it with fresh-Snapshot
  verification, and `Shortcut` + label-based `Type` filled the Run edit field
  with exact readback before a fresh Snapshot and Escape cleanup. Restoring
  the previous window required an explicit taskbar click and verification.
- Not yet exercised live: reboot/logoff persistence of the task, Windows 10,
  non-admin users, and non-English Windows locales.

## Reference environment

- Linux controller: `awesun-cli` 1.0.9, `uv` on PATH, AweSun account logged in.
- Windows target: AweSun Windows client 16.8.0.34767 on Windows 11 IoT
  Enterprise LTSC 2024, interactive Administrator session, 2560×1600 display.
- Connection: bound device plus host access password, using `--remote-id`.
  Device-list cache once reported the target offline while the client was
  online.
- Engine verification: manual caches contained
  `windows_mcp-0.8.5.dist-info` (Python 3.13.9) and
  `windows_mcp-0.9.1.dist-info` (Python 3.14). The managed install reports
  `windows_mcp_installed_version: 0.9.1`; the MCP `serverInfo.version` 4.2.10
  is the FastMCP framework version, not the package version.

## Observed constraints and behavior

- **`--fastcode` is not enough.** With `awesun-cli` 1.0.9 it allowed only
  `desktop` and `file`; `cmd` and `forward` need a bound device and its host
  access password (or a saved device grant).
- **Device-list state can be stale.** `awesun-cli config clean-cache` followed
  by another device query resolved an online target that was displayed as
  offline. Preflight performs one refresh/retry of this kind.
- **Fresh sessions can lie.** AweSun can report a newly connected session as
  connected while `session exec` still returns `FAIL`, and can leave an older
  session marked disconnected. The helper rechecks the connection after a
  short settle period, retries a failed exec, disconnects a phantom session
  and reconnects once if needed.
- **Forward target names are stateful.** In pass 1 `127.0.0.1:8000` failed
  while `localhost:8000` configured. In pass 2 `localhost:8000` itself failed
  with the same `exec` error while Windows-MCP was listening and while
  `localhost:8001`/`localhost:9000` configured; a temporary relay reached the
  engine. The stale entries persisted across forward-session reconnects and
  local daemon restarts. In the install pass, the equivalent loopback name
  `localhost.` configured and actually reached the authenticated managed
  engine (`doctor ready: true`). The helper tries `localhost`, then
  `localhost.`. If both are rejected, remote AweSun forward state needs a
  reset; accumulating more aliases is not a general fix.
- **Reconnects restore existing forward listeners.** After all sessions were
  disconnected, a new forward session automatically recreated local
  `127.0.0.1` listeners for the account's previous channel mappings. Calling
  `forward config` for one of those targets still failed because the mapping
  already existed. The helper now enumerates `awesun-cli`-owned loopback
  listeners and probes each for an authenticated Windows-MCP `initialize`
  response before creating a new channel. This reuses a restored tunnel
  without adding another mapping; fresh mappings use a unique channel id so
  stale channel names cannot block them.
- **`session exec` output must be parsed for CLI status.** The command can
  return exit code 0 while the displayed status is `FAIL`. The helper checks
  the `STATUS MESSAGE` result and retries transient failures.
- **File-transfer completion is unreliable for downloads.** A down transfer
  can report `finished` before bytes are present, or remain `wait` after the
  local file is complete. The helper ignores the transfer state for success
  and waits for two stable local-size observations instead. This matters for
  Check JSON and the private config.
- **PowerShell native stderr is not benign under `Stop`.** A clean Windows
  install aborted at `uv python install` because uv wrote “Python 3.14 is
  already installed” to stderr while `$ErrorActionPreference` was `Stop`.
  Native calls in Install now go through a capture helper that temporarily
  uses `Continue`; the retry completed.
- **Check vs `uvx` are different installations.** `bootstrap.ps1 -Mode Check`
  inspects the `uv tool` installation. It does not see a transient `uvx` cache
  environment and reports `windows_mcp_installed_version: null` for a manual
  instance. Package-version evidence for a manual instance comes from the
  cache's `windows_mcp-<version>.dist-info`.
- **The managed ONLOGON task can detach its server process.** The task action
  runs `start-server.cmd`, and the task can report `Ready` while the
  `python -m windows_mcp serve` child still listens on port 8000. `schtasks
  /End` then does not free the port; `-Mode Install` fails its port-closed
  check rather than killing an unidentified process. To reset, verify the
  listener and its command line belong to the managed install, terminate that
  process tree, and rerun `prepare`/`install`. A manual `uvx` instance is
  reported by the helper as `stop_manual_server`.
- **Closing a transient injected dialog may not restore foreground.** After
  `win+r`, typing into the Run field, and closing with Escape, a fresh
  Snapshot reported no active window even though the previous Edge window
  remained open. Clicking the Edge taskbar button restored focus and its UIA
  tree. Always verify the focused window after injected dialog actions and
  restore the intended window explicitly.
- **AweSun internal services can outlive a reset.** After repeated session
  create/disconnect cycles, more than one `awesun-cli --internal-service`
  process was observed after `stop-daemon`. Confirm ownership and listening
  ports before terminating test daemons; do not kill unrelated sessions.
