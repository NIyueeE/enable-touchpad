# Windows-MCP engine

Windows-MCP is the required UIA and action engine for the remote Windows
Computer Use profile. The AweSun CLI remains the transport; Windows-MCP is not
an AweSun component and does not replace AweSun.

The canonical Linux-side orchestrator is
`scripts/bootstrap_remote_windows.py`; see `../SKILL.md`. This reference keeps
the engine, bootstrap and failure details it wraps.

Pinned dependency metadata lives in `../windows/requirements.json`:

- Windows-MCP **0.9.1** (MIT), Windows 10–11
- Python **3.14+**, managed by `uv`
- `streamable-http` on `127.0.0.1:8000`, path `/mcp/`
- default tool exclusions: `PowerShell`, `Registry`

Upstream references: [Windows-MCP](https://github.com/CursorTouch/Windows-MCP),
[v0.9.1 release](https://github.com/CursorTouch/Windows-MCP/releases/tag/v0.9.1),
[PyPI metadata](https://pypi.org/project/windows-mcp/).

## Package version versus server version

Windows-MCP constructs its FastMCP server with a name but no package version.
The MCP `serverInfo.version` therefore reflects the framework, not the
Windows-MCP package. Verify the Windows-MCP package pin with
`windows/bootstrap.ps1 -Mode Check` (`windows_mcp_installed_version`), not with
the adapter's reported server version. The MCP server was created this way in
`src/windows_mcp/__main__.py` in the inspected 0.9.1 source.

## Windows bootstrap

The bootstrap is a Windows PowerShell 5.1 script and must run on the target.
It reads the manifest next to it, so upload both
`windows/requirements.json` and `windows/bootstrap.ps1`. From an AweSun `cmd`
session:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\path\to\windows\bootstrap.ps1 -Mode Check
```

`-Mode Check` is read-only and prints a JSON status: OS, session id, interactive
flag, uv path, installed package version, config/auth state, scheduled task,
listening state and telemetry off state, plus a `ready` boolean.

`-Mode Install` is a provisioning action. It requires explicit user approval
and:

1. Installs user-scoped `uv` using Astral's installer if it is missing.
2. Installs Python 3.14+ through uv.
3. Installs the pinned `windows-mcp==0.9.1` with
   `uv tool install --python 3.14 --force`.
4. Writes a canonical `%USERPROFILE%\.windows-mcp\config.toml` with the loopback
   streamable-HTTP transport, a generated auth key, the excluded tools and the
   desktop-control settings. If an auth key already exists in the config, it is
   preserved; other config content is replaced.
5. Registers and starts the user-level `windows-mcp-server` ONLOGON task via
   `windows-mcp install --force`.
6. Sets `ANONYMIZED_TELEMETRY=false` in the user environment and in the
   generated `start-server.cmd` unless `-KeepTelemetry` is passed, then restarts
   the task.
7. Waits for the loopback port to listen.

Use `-Unattended` only on a dedicated test machine. It sets
`consent_countdown_seconds = 0` instead of the default 10 seconds. The
desktop-control gate and the user takeover hotkey remain enabled.

The script does not install AweSun itself. It also does not print the generated
auth key. The installed server remains running and registered at logon because
it is a hard dependency; remove it only on the user's request.

The ONLOGON action can detach its `start-server.cmd` process tree while the
task itself reports ready. In that state `schtasks /End` does not free port
8000, and `-Mode Install` fails its port-closed check instead of terminating an
unverified listener. Stop the managed tree after confirming its command line,
then retry.

## Manual uvx start (diagnostic only)

The bootstrap is the supported, reproducible deployment. For a temporary
diagnostic server, pin both the package and Python:

```sh
uvx --python 3.14 --from windows-mcp==0.9.1 windows-mcp serve \
  --transport streamable-http --host 127.0.0.1 --port 8000
```

Bare `uvx windows-mcp serve` is not equivalent. It has no auth key, tool
exclusions or persistent task, and the version it resolves depends on uv's
Python selection. The adapter's required-tool check catches the common
`ControlStatus`-missing case. Use a manual instance only to diagnose, then
return to the bootstrap. The live version history is in `field-notes.md`.

## Configuration and auth

The bootstrap writes the canonical config. Relevant fields:

```toml
[server]
transport = "streamable-http"
host = "127.0.0.1"
port = 8000
auth_key = "<generated>"

[tools]
exclude = ["PowerShell", "Registry"]

[control]
enabled = true
policy = "relaxed"
idle_timeout_seconds = 10.0
consent_countdown_seconds = 10
```

The auth key is a bearer token for the MCP endpoint. Never put it in the
repository, a skill file, an issue, or a chat message. The recommended transfer
is to copy the Windows config into a private local file without printing it:

```sh
install -d -m 700 "$HOME/.config/use-remote-windows"
(umask 077; awesun-cli session exec <cmd_session> "powershell.exe" "-NoProfile" "-Command" 'Get-Content -Raw "$env:USERPROFILE\.windows-mcp\config.toml"' > "$HOME/.config/use-remote-windows/windows-mcp.toml")
```

An AweSun `file` session download of that config file works too. The bootstrap
helper performs that transfer and saves the result privately; the adapter
reads `server.auth_key` from the file via the state file, `--auth-key-config`
or `WINDOWS_MCP_AUTH_KEY_CONFIG` and never echoes it. If the key is rotated,
restart Windows-MCP and refresh the local copy.

## Transport and authentication

Keep Windows-MCP bound to `127.0.0.1`. Use an AweSun `forward` session to map
that port to the Linux host:

```sh
awesun-cli forward config <forward_session_id> \
  --channels '[{"channel_id":"windows-mcp-01","address":"localhost","port":8000}]'
```

Read the dynamically assigned local port from the returned table. The local
adapter rejects non-loopback URLs unless `--allow-non-loopback` is passed. The
bearer token is sent as `Authorization: Bearer <key>`. TLS is not needed on the
loopback hop through the AweSun tunnel; do not expose this server on a LAN
interface.

Use a fresh channel id and `localhost` as a fresh remote target address; the
adapter's local endpoint remains `127.0.0.1:<local_port>`. AweSun preserves
configured forward entries, including across session reconnects. Reconnecting
the `forward` session restores those entries as local listeners; the helper
enumerates `awesun-cli`-owned loopback listeners and sends an authenticated MCP
`initialize` probe to each, reusing the working port instead of asking AweSun
to reconfigure the same target. If none answers, it creates a uniquely named
channel with `localhost`, then `localhost.`. If both are rejected, reset the
remote AweSun forward state rather than accumulating more aliases. Forward
configuration can fail because of this state rather than engine health; verify
engine state with the adapter rather than from the forward error alone.

MCP calls each work through `awesun-cli forward`, so the forward session and
the MCP server must stay alive for the duration of a test. With
`awesun-cli` 1.0.9, `--fastcode` cannot open `cmd` or `forward` at all; use a
bound device and its host access password with `--remote-id`.

## Tool surface and semantics

The manifest's required tools include the core observation/action set:
`Snapshot`, `Screenshot`, `Click`, `Type`, `Scroll`, `Move`, `Shortcut`,
`Wait`, `WaitFor`, `App`, `Clipboard`, `DisplayInventory`, `FileSystem`,
`Process` and `ControlStatus`. Windows-MCP 0.9.1 exposes more tools (for
example `MultiEdit`, `MultiSelect`, `Notification`, `Scrape`, `PowerShell`,
`Registry`); `PowerShell` and `Registry` are excluded by the managed config.

- **Observation:** call `Snapshot` with `use_vision=false` first. It returns
  desktop/window metadata and the UIA-derived interactive tree. `Screenshot`
  is the fast visual fallback, not the default observation layer. Images are
  saved by the local adapter to local files and represented by paths.
- **Action targeting:** labels refer to the latest `Snapshot`. Re-snapshot
  after an action. `Click` and `Type` accept a label, but resolve it to screen
  coordinates and inject mouse/keyboard input; they are not direct
  `InvokePattern`/`ValuePattern` execution. `Type` can use UIA `ValuePattern`
  internally for field readback and clearing, but the overall action layer is
  coordinate injection. Report this distinction honestly.
- **Verification:** use `WaitFor` conditions (`text_exists`, `active_window`,
  `element_exists`, `element_enabled`, `focused_element`) and fresh snapshots.
  Read the application's own trace when available.
- **Desktop control:** enabled by default with the `relaxed` policy. The first
  direct input call opens a 10-second consent countdown; an unanswered countdown
  starts control, so unattended runs still work. The user can take back control
  with the documented hotkey. This gate is a safety UX, not an authorization or
  security boundary.
- **Input limit:** Windows-MCP actions use injected input. An application that
  filters injected input must be validated with virtual hardware or real
  input; follow the application-specific rules in the consuming project's
  `AGENTS.md`.

## Local adapter

The adapter is `scripts/remote_windows.py`. Its PEP 723 metadata pins
`mcp==2.4.0`; invoke it from the skill base directory with `uv run`.

```sh
uv run scripts/remote_windows.py doctor
uv run scripts/remote_windows.py tools
uv run scripts/remote_windows.py call Snapshot --args '{"use_vision": false}'
```

- `doctor` checks `awesun-cli` login/session and the MCP connection, required
  tools and the advertised server information; prints JSON and exits 0 only
  when `ready` is true. The advertised MCP server version is the FastMCP
  framework version, not the Windows-MCP package version.
- `tools` prints the MCP tool names and server information.
- `call` invokes one tool, prints text/structured content as JSON and writes any
  returned images to a local directory (a temporary one by default).
- By default the adapter reads the bootstrap helper's state file
  (`~/.config/use-remote-windows/state.json`, or
  `$WINDOWS_MCP_STATE`/`--state-file`). Without a state file, pass `--url` or
  `WINDOWS_MCP_URL` and supply the token through `--auth-key-config`,
  `--auth-key-file`, `WINDOWS_MCP_AUTH_KEY_CONFIG`,
  `WINDOWS_MCP_AUTH_KEY_FILE` or `WINDOWS_MCP_AUTH_KEY`.
- The adapter itself does not manage AweSun sessions, forward tunnels or device
  binding. Use the bootstrap helper for that.

Offline tests:

```sh
uv run tests/test_remote_windows.py
```

The integration tests start a local MCP server in-process, check bearer
authentication, tool listing, `doctor`, and a `Snapshot` call. They do not test
the real Windows-MCP package or Windows UIA. See `field-notes.md` for live
validation history and the current implementation status.

## Failure matrix

| Symptom | Likely cause | Action |
|---------|--------------|--------|
| 401 / 403 | wrong, missing or rotated auth key | refresh the config copy; restart Windows-MCP if rotated |
| connection refused | server not running, wrong port or no forward | run bootstrap Check; recreate the forward session |
| doctor reports missing `ControlStatus` | bare uvx selected Windows-MCP 0.8.5 with Python 3.13 | pin `--python 3.14 --from windows-mcp==0.9.1`, or run bootstrap |
| doctor reports other missing tools | wrong server/version or tool filter | compare bootstrap version; rebuild from the pinned manifest |
| forward config fails with `exec ... failed` | stale AweSun forward state for that channel/address, or the mapping already exists | let the helper probe restored listeners first; if none answers and both `localhost` targets are rejected, reset the remote forward state |
| `session exec` returns `FAIL` just after connect | AweSun reports connected before the channel is ready | the helper confirms and retries; disconnect/reconnect the session when doing it manually |
| bootstrap `ready=false` | uv/package missing, config missing, task missing, port closed or non-interactive session | run `-Mode Install` after approval; verify session id and interactive desktop |
| Check says `ready=false` while port 8000 listens and the task is absent | a manual `uvx` server holds the port | stop that manual process, rerun `prepare`, then install |
| tool calls fail in a locked session | no interactive desktop | unlock/log in and keep the session active |
| access denied (UIPI) | target window higher integrity | do not auto-elevate; report the block |
| Snapshot hangs or is incomplete | pathological/unsupported app tree | use a bounded region/tool timeout, then Screenshot fallback |
| app closes when a client exits | Windows-MCP not installed as its user-level task | rerun bootstrap Install; inspect server logs |
