---
name: use-remote-windows
description: "通过 AweSun(向日葵) 远程操作 Windows 的通用工作流：设备预检、Windows-MCP bootstrap、UIA 快照、结构化动作与验证。适用于远程 Windows 控制、Windows 应用测试、UI 自动化和远程测试机管理。"
version: "0.3.2"
---

# Use Remote Windows

AweSun (`awesun-cli`) is the remote transport. Windows-MCP is the required UIA
and action engine. The skill provides:

- `scripts/bootstrap_remote_windows.py` — Linux-side preflight/bootstrap helper
  for sessions, file staging, the Windows-MCP Check/Install gate, the forward
  tunnel and the local state file.
- `scripts/remote_windows.py` — local MCP adapter (`doctor`, `tools`, `call`)
  that can read the helper's state file.
- `windows/bootstrap.ps1` and `windows/requirements.json` — Windows-side
  `-Mode Check` / approved `-Mode Install` and the pinned dependency manifest.
- References for the UIA loop, Windows-MCP details, upstream AweSun commands
  and observed environment behavior.

Run the commands below with this skill's directory as the working directory.
Project-specific prerequisites and verification hooks belong in the consuming
repository's `AGENTS.md`; this skill intentionally contains none.

## Hard dependencies

- An AweSun CLI login on the Linux controller and the AweSun GUI client on the
  Windows target.
- A bound device with a host access password or a saved `awesun-cli device
  grant`. `--fastcode` is not enough: in `awesun-cli` 1.0.9 it cannot open
  `cmd` or `forward`, which this workflow needs.
- Windows-MCP 0.9.1 on Python 3.14+ per the pinned manifest, reachable over
  loopback streamable HTTP.
- An unlocked, logged-in interactive Windows desktop. A Windows service or
  session 0 is not valid.

File transfer and command work can use `awesun-cli` alone. The full
computer-use profile stops when Windows-MCP is missing or unreachable instead
of silently degrading to screenshot-only control. Windows-Use and other nested
LLM agents are out of scope.

## Dependency declarations

The Linux scripts use PEP 723 inline metadata and run with `uv run`; the skill
has no Python project file or lockfile. `scripts/bootstrap_remote_windows.py`
and its test are standard-library-only with `requires-python = ">=3.11"`.
`scripts/remote_windows.py` and its integration test add the exact
`mcp==2.4.0` dependency. `scripts/coordinates.py` is an upstream
standard-library helper without a PEP 723 block.

The Windows side is not a PEP 723/`uv run` workflow. `windows/bootstrap.ps1` is
PowerShell and reads `windows/requirements.json`; it runs
`uv python install 3.14` and
`uv tool install --python 3.14 --force windows-mcp==0.9.1`. The persistent
ONLOGON task starts the installed `windows-mcp.exe`, not `uv run`. Change the
Windows pin in the manifest, not in a Python script header.

## Bootstrap contract

### Inputs to collect once

Ask the user for:

- the target remote id (a bound device, not a fastcode);
- confirmation that the Windows AweSun client is online and the desktop is
  unlocked;
- explicit approval before any provisioning (`-Mode Install` or the helper's
  `install` command);
- a secure credential source. Preferred: a private 0600 file at
  `~/.config/use-remote-windows/awesun-host-access.key` (or a path passed with
  `--host-access-file`). A saved `awesun-cli device grant` is an alternative.
  Never ask the user to paste the host access password into chat or put it in
  the repository.

### State and credentials

One JSON state file per target is kept at
`~/.config/use-remote-windows/state.json` by default (`XDG_CONFIG_HOME` is
honored). It records the target's remote id, name and hostname, the session
ids, the remote staging directory, the Check result, the forward local port,
the install outcome and the path to the private Windows-MCP config. It never
stores the host access password, the Windows-MCP bearer key or other secrets.
The adapter reads the same file through `--state-file` or `WINDOWS_MCP_STATE`.

Use a separate `--state-file` for each target; do not run concurrent
bootstraps for the same target. The helper reuses only sessions recorded in
this state file and verifies the target hostname before trusting them. Unknown
AweSun sessions are left alone. When not using the defaults, pass the same
`--state-file`, `--host-access-file` or `--use-saved-grant` options to every
helper invocation.

### Stage 0 — preflight

```sh
uv run scripts/bootstrap_remote_windows.py preflight --remote-id <remote-id>
```

Preflight checks the Linux controller (`awesun-cli` and login), the target's
online state (refreshing AweSun's device cache once if it first appears
offline), and the credential source. It does not install anything or open a
session. Continue only when it reports the controller and target as usable. If
the host access file is missing, either create it privately or confirm that a
saved device grant exists and pass `--use-saved-grant`.

### Stage 1 — prepare and Check

```sh
uv run scripts/bootstrap_remote_windows.py prepare --remote-id <remote-id>
```

The helper opens, or safely reuses from state, a `cmd`, `file` and `forward`
session. It uploads `windows/requirements.json` and `windows/bootstrap.ps1` to
a private Windows temp directory, runs `bootstrap.ps1 -Mode Check` with its
JSON redirected to a file, and fetches that file through the `file` session.
When Check is ready, it also transfers the private Windows-MCP config and
sets up the forward. AweSun restores previously configured channel mappings
when it reconnects the forward session; the helper enumerates the daemon's
loopback listeners and probes them for an authenticated Windows-MCP response,
reusing a working mapping before attempting to configure a fresh one. It saves
the outcome in the state file. Follow its returned `next_action` rather than
inferring progress from a generic `doctor` result. A fresh forward target tries
`localhost`, then the equivalent `localhost.` when AweSun has a stale mapping.
If no restored listener answers and both fresh targets are rejected, stop and
reset the remote AweSun forward state rather than accumulating more sessions or
aliases.

If Check is `ready: false` because the managed config, auth key or ONLOGON task
is absent, that is a clean target rather than an engine failure. Ask the user
for approval and continue with the install stage. If `server_listening` is
true while no scheduled task is installed, an unmanaged manual server is
present; stop it after approval and rerun `prepare` before installing. If
Check reports a different dependency problem, fix that or stop; do not skip
ahead to doctor.

### Stage 2 — install, only with explicit approval

```sh
uv run scripts/bootstrap_remote_windows.py install --user-approved-install
```

Pass this flag only after the user has explicitly approved installing and
persisting Windows-MCP. The helper reruns Check, runs
`bootstrap.ps1 -Mode Install`, waits for completion without relying on a
long-lived `session exec`, and refreshes Check and the state file. If Check is
already ready, the helper refreshes verification without rerunning Install. A
fresh Install may start, stop or re-register the Windows-MCP user task. Do not
pass `--unattended` or `--keep-telemetry` to the helper (which pass
`-Unattended` or `-KeepTelemetry` to the script) unless the user specifically
requests them.

### Stage 3 — verify and first observation

```sh
uv run scripts/remote_windows.py doctor
uv run scripts/remote_windows.py call Snapshot \
  --args '{"use_vision": false}'
```

If you used a non-default state file, pass `--state-file <path>` to both
commands. `doctor` must report `ready: true`, an authenticated MCP connection
and all required tools. The managed bootstrap is complete only when both the
Windows bootstrap Check and the adapter doctor report ready. A manual `uvx`
diagnostic instance can have a ready doctor while Check remains false; report
it as diagnostic, not as the managed profile.

## The action loop

Before the first input-injecting tool call, tell the user that remote input is
starting and ask them to keep hands off the shared desktop until the handoff.

1. Observe with `Snapshot` and `use_vision: false` first.
2. Choose labels only from that snapshot; labels and positions go stale.
3. Act through Windows-MCP tools (`Click`, `Type`, `Scroll`, `Move`,
   `Shortcut`, `App`, `WaitFor`, ...). `Click` and `Type` resolve UIA labels to
   coordinates and inject input; they are not direct `InvokePattern` or
   `ValuePattern` execution.
4. Verify with a fresh `Snapshot` or `WaitFor`, and with the application's own
   trace when the consuming project's `AGENTS.md` defines one.
5. If the helper's state indicates stale sessions or a broken tunnel, rerun
   `prepare`; do not create unrecorded sessions.
6. Release and hand off after verifying completion: stop input, remove
   transient dialogs or windows created solely for the test without discarding
   requested results, and restore the pre-task foreground window when
   practical. Confirm that state with a fresh `Snapshot`, then visibly state in
   the user's language that the task is complete, input has stopped and desktop
   control is released (for example,
   `操作完成，已停止远程输入并交还桌面控制。`). Say whether the AweSun sessions
   and Windows-MCP remain running for follow-up. Treat that statement as a hard
   barrier: send no further injected input until the user asks for more work.

See `references/remote-windows-guide.md` for the manual equivalent, evidence
rules and cleanup.

## Hard rules

- Do not use `--fastcode` for `cmd` or `forward` under `awesun-cli` 1.0.9; use
  the bound-device path and a host access password or saved grant.
- Never print, copy into the repository, or request in chat a host access
  password, bearer key or other secret. Use 0600 files; the helper handles
  them without echoing.
- Use `localhost`, then `localhost.`, as fresh AweSun forward target addresses.
  A forward error is not proof that Windows-MCP is down. Reconnected forward
  sessions can restore existing channels, so let the helper find a working
  authenticated loopback listener before configuring a new channel; if no
  restored listener answers and both fresh targets are rejected, reset the
  remote AweSun forward state instead of trying more aliases.
- Do not create parallel session sets for one target or kill unknown sessions.
  One helper state owns the sessions it created.
- Do not auto-install, auto-elevate, enable extra tools or stop the engine
  without approval. Do not switch to screenshot-only control when the UIA
  dependency is unavailable; report the dependency failure.
- The managed Windows-MCP config excludes `PowerShell` and `Registry`. Do not
  enable them without a concrete, user-approved reason; use the AweSun `cmd`
  session for shell work.
- Input injected through Windows-MCP is not physical input. If the target
  application filters injected events, use virtual hardware or real input for
  that validation.
- Treat injected input as a human handoff: announce before the first input
  action; after verified completion, stop input, clean up transient UI, restore
  the prior foreground when practical, and explicitly state that input has
  stopped and desktop control is released. Send no further input after that
  statement until the user asks for more work.
- Keep another LLM agent (Windows-Use or equivalent) out of the loop.

## References

| Task | Reference |
|------|-----------|
| Manual connection procedure, UIA loop, evidence rules | `references/remote-windows-guide.md` |
| Windows-MCP pin, bootstrap semantics, auth, tool policy and failures | `references/windows-mcp.md` |
| Live environment observations, implementation status and validation history | `references/field-notes.md` |
| Upstream AweSun scenario documentation | `references/*-guide.md` |
| Pixel-to-normalized coordinate helper | `scripts/coordinates.py` |
