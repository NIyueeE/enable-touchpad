---
name: use-remote-windows
description: "通过 AweSun(向日葵) 远程操作 Windows 的项目级工作流：远程环境准备、Windows-MCP 强制依赖、UIA 快照、结构化动作与验证。适用于远程 Windows 控制、Windows 应用测试、UI 自动化和远程测试机管理。"
version: "0.2.0"
---

# Use Remote Windows

Project-owned fork of the MIT-licensed `OrayDev/awesun-cli-skill` v1.0.6,
extended with the project's Windows computer-use workflow. The full profile
has hard Windows-side dependencies: the AweSun GUI client and Windows-MCP. The
Linux-side `awesun-cli` remains the session, file and loopback-forward
transport. This skill owns the bootstrap/doctor prompts and a thin local
adapter; it does not modify or embed Windows-MCP.

## Scope and dependency contract

- **AweSun CLI (Linux)** + **AweSun GUI client (Windows)**: connection,
  Windows `cmd`, file transfer, desktop fallback and loopback forwarding.
- **Windows-MCP (Windows)**: required UIA/Computer Use engine for this skill.
  The pinned version and tool set live in `windows/requirements.json`. Its
  Python 3.14+ runtime is managed by `uv` during bootstrap.
- An active, unlocked **interactive user desktop** is required. Windows-MCP
  cannot be replaced by a Windows service in session 0.
- **WebView2 Runtime** is needed by the `enable-touchpad` Tauri test build.
- Not required: the AweSun official `awesun-mcp-server.exe`, an "accessibility
  mode" setting, Inspect.exe, or a custom PowerShell UIA helper.
- File transfer and Windows command tasks can use `awesun-cli` alone. The
  full UIA/CUA workflow requires Windows-MCP; if it is missing or unreachable,
  stop and report the dependency failure instead of silently degrading to
  screenshots.

Read `references/windows-mcp.md` for the pinned engine details, authentication,
tool policy and failure matrix. Read `references/remote-windows-guide.md` for
the connection procedure and the UIA-first loop.

## Current implementation status

Implemented in this skill:

- `windows/requirements.json` — pinned Windows-MCP version, Python version,
  transport, required tools and default excluded tools.
- `windows/bootstrap.ps1` — read-only `-Mode Check` and approved `-Mode Install`
  provisioning.
- `scripts/remote_windows.py` — local MCP adapter with `doctor`, `tools` and
  `call`.
- `tests/test_remote_windows.py` — offline unit tests and MCP integration tests.

The adapter passes offline tests against a mock MCP server. The bootstrap has
been syntax-checked and its `-Mode Check` path has run live; `-Mode Install`
still needs a live Windows validation. Do not report a managed target as ready
until both the bootstrap `-Mode Check` and the adapter `doctor` succeed.

Two live passes have exercised the AweSun-forward/UIA path. A manually started
Windows-MCP 0.8.5 instance returned a `Snapshot` but lacked `ControlStatus`. A
later manually started Windows-MCP 0.9.1 instance on Python 3.14 exposed
`ControlStatus`, returned a `Snapshot`, and made the adapter's `doctor` report
`ready: true`. It was still a diagnostic `uvx` instance: `bootstrap -Mode
Check` returned `ready: false` because the canonical config, auth key,
ONLOGON task and `uv tool install` record were absent, and the default tool
exclusions were not applied. The bootstrap Check was fixed after a live run
showed it aborting on a missing scheduled task; `-Mode Install` remains
unvalidated.

## Field-verified constraints

These were observed on a live Windows target with `awesun-cli` 1.0.9 and an
AweSun Windows client 16.8.0.34767:

- **This workflow needs a bound device.** `--fastcode` allows only `desktop`
  and `file`; it rejects `cmd` and `forward`. Connect by `--remote-id` with the
  host access password to get the three session types needed for Windows-MCP.
  A temporary fastcode session cannot replace that setup.
- **Do not trust an offline device-list result blindly.** If the target UI says
  it is online, run `awesun-cli config clean-cache` and query `device ls`
  again before reporting it offline.
- **Use `localhost` as the forward target address.** Forwarding
  `127.0.0.1:8000` failed with `failed to set forward config: exec ... failed`;
  forwarding `localhost:8000` succeeded, although Windows-MCP itself binds
  `127.0.0.1:8000`. Verify the chosen channel with a small probe.
- **Do not start with bare `uvx windows-mcp serve`.** If uv picks Python 3.13,
  it resolves Windows-MCP 0.8.5 instead of the pinned 0.9.1; that instance lacks
  `ControlStatus`. Use the bootstrap, or run
  `uvx --python 3.14 --from windows-mcp==0.9.1 windows-mcp serve` with the
  streamable-HTTP flags.
- **`session exec` is fragile for large or long-running output.** Unfiltered
  `tasklist`/`netstat` and long PowerShell probes can time out and leave the
  command session unresponsive. Use short commands, or write diagnostics to a
  file and retrieve them through a `file` session. If a session hangs after a
  timeout, disconnect and reconnect it.

## First connection

1. **Controller preflight:** run `awesun-cli login status` and
   `awesun-cli session ls`. Reuse an existing session when possible.
   For this workflow, connect to the bound device by `--remote-id` with its
   host access password; `--fastcode` can open only `desktop` and `file`.
2. **Remote dependency check:** upload `windows/requirements.json` and
   `windows/bootstrap.ps1` to the Windows target (a `file` session works).
   From a `cmd` session, run:

   ```powershell
   powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\path\to\windows\bootstrap.ps1 -Mode Check
   ```

3. **Provision only with approval:** `-Mode Install` installs `uv`/Python if
   needed, installs the pinned Windows-MCP package, writes the canonical
   config, registers the Windows-MCP logon task and starts it. It is an
   explicit software-installation and persistence action; get the user's
   approval first. Use `-Unattended` only on a dedicated test machine if the
   desktop-control consent countdown should be zero.
4. **Tunnel the engine:** open an AweSun `forward` session for Windows loopback
   port 8000 and read the dynamically assigned local port:

   ```sh
   awesun-cli forward config <forward_session_id> \
     --channels '[{"channel_id":"windows-mcp","address":"localhost","port":8000}]'
   ```

   The remote target address is `localhost`; the adapter still connects to
   `127.0.0.1:<local_port>` on the Linux side.

5. **Get the bearer key without printing it:** the key is `server.auth_key` in
   `%USERPROFILE%\.windows-mcp\config.toml`. Copy that file to a private local
   file or extract the key through a no-output pipeline; never paste it into
   the conversation or repository. The adapter can read a downloaded config
   with `--auth-key-config`. See `references/windows-mcp.md`.
6. **Run the local doctor:** with the skill base directory as the working root:

   ```sh
   export WINDOWS_MCP_URL='http://127.0.0.1:<local_port>/mcp/'
   export WINDOWS_MCP_AUTH_KEY_CONFIG="$HOME/.config/use-remote-windows/windows-mcp.toml"
   uv run scripts/remote_windows.py doctor
   ```

   `ready: true` requires the AweSun host checks, an authenticated MCP
   connection and every required tool. The bootstrap Check separately verifies
   the pinned Windows-MCP package version. The adapter always enforces a
   loopback endpoint unless `--allow-non-loopback` is passed.

## The loop

1. **Observe with `Snapshot` first**, not `Screenshot`:
   `uv run scripts/remote_windows.py call Snapshot --args '{"use_vision": false}'`.
   It returns the desktop/window state and interactive elements. Use
   `Screenshot` only for visual-only questions, missing UIA data or a failed
   assertion.
2. **Choose labels from the latest snapshot only.** Re-read after every action;
   labels and element positions can become stale.
3. **Act with Windows-MCP.** Prefer its UIA-guided tools (`Click`, `Type`,
   `Scroll`, `Move`, `Shortcut`, `App`, `MultiEdit`, `MultiSelect`, `WaitFor`).
   `Click`/`Type` accept a UIA label but resolve it to coordinates and inject
   input; they are not direct `InvokePattern` calls. `Type` may use UIA
   `ValuePattern` for field readback/clearing internally.
4. **Verify** with another `Snapshot` or `WaitFor`, and with application logs
   when available. For `enable-touchpad`, read
   `%APPDATA%\enable-touchpad\enable-touchpad-webview.ndjson`.
5. **Close transport:** disconnect the `cmd`/`forward` sessions and run
   `awesun-cli stop-daemon`. Windows-MCP itself is the required persistent
   engine and remains installed/running; remove it only on the user's request.

## Action semantics and hard rules

- **Do not claim strict UIA Pattern-first.** Windows-MCP uses UIA-derived labels
  but its click/type actions are coordinate input under the hood. Report the
  actual channel and tool used.
- Use `Snapshot` with `use_vision: false` for the default low-image loop.
  A screenshot is never sent through this adapter by default; when requested,
  images are written to local files and only their paths are returned.
- UIA labels are valid only for the snapshot that produced them. Verify every
  action; do not chain stale labels.
- The default server config excludes `PowerShell` and `Registry`. Do not enable
  them without a concrete need; use the AweSun `cmd` session for shell work.
- Do not read passwords, type secrets into fields, or print auth keys. No
  credentials belong in the repository.
- Do not auto-elevate. UIPI can block elevated windows; report the block.
- Injected input is not physical input. The project's exit guard filters
  `LLKHF_INJECTED`; validate CapsLock, low-level hooks and the precision
  touchpad with a virtual USB HID or real hardware.
- Keep `Windows-Use` and other nested LLM agents out of the loop. DSH is the
  planner; Windows-MCP is the execution engine.
- Installing/reinstalling dependencies, enabling extra tools, stopping the
  engine, persistent services and AweSun device binding all need explicit user
  approval.

## Reference map

| Task | Reference |
|------|-----------|
| Windows-MCP pin, install, auth, tool policy and failure matrix | `references/windows-mcp.md` |
| Remote Windows connection procedure and UIA-first loop | `references/remote-windows-guide.md` |
| Account and authentication | `references/account-guide.md` |
| Device discovery, power control and grants | `references/device-guide.md` |
| Target resolution and connection credentials | `references/connection-guide.md` |
| Desktop screenshot, mouse and keyboard fallback | `references/desktop-guide.md` |
| File browse and transfer | `references/file-guide.md` |
| Windows `cmd` / Linux or macOS `ssh` execution | `references/remote-exec-guide.md` |
| Loopback port forwarding | `references/port-forwarding-guide.md` |
| Visual element locating and normalized coordinates | `references/ui-locator.md`, `references/ui-patterns.md`, `scripts/coordinates.py` |
