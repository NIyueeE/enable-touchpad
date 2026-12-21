# Remote Windows guide

This guide covers preparing and connecting a Windows target for the project's
Computer Use profile. Windows-MCP is a hard dependency for the UIA/action engine
and AweSun is the hard dependency for transport. See `windows-mcp.md` for the
engine version, bootstrap details, authentication and failure matrix.

## 1. What runs where

| Host | Component | Role |
|------|-----------|------|
| Linux DSH container | `awesun-cli` | Login, sessions, Windows `cmd`, file transfer, loopback forward |
| Linux DSH container | `scripts/remote_windows.py` | Local MCP adapter (`doctor`, `tools`, `call`) |
| Linux DSH container | DSH agent | Reads structured state, chooses actions, verifies results |
| Windows target | AweSun GUI client | Remote-control endpoint in the tray |
| Windows target | Windows-MCP 0.9.1 (Python 3.14+) | Required UIA/snapshot, action and screenshot engine |
| Windows target | Test app (for example `enable-touchpad.exe`) | Target of the test loop |

The AweSun `desktop` session is a remote video and injected-input stream. It
has no UI Automation tree. UIA and interactive element labels come from
Windows-MCP, which must run in the active interactive Windows user session.

## 2. Target state

Before testing, the target must have:

- AweSun Windows GUI client running; remote control, keyboard/mouse, clipboard
  sync and file transfer permitted. Keep it in the notification area.
- An unlocked, logged-in interactive desktop. Locked screens, disconnected
  sessions and Windows session 0 are invalid.
- Windows-MCP installed at the pinned version with its Python 3.14+ runtime
  managed by uv. `windows/bootstrap.ps1 -Mode Check` must report `ready: true`.
- WebView2 Runtime for the `enable-touchpad` Tauri build (Windows 11 normally
  includes it).
- The latest test build available for upload. Upload it through an AweSun
  `file` session; no manual browser download is needed on the target.

No "accessibility mode" setting is required. Inspect.exe, Accessibility
Insights and FlaUI are optional debugging aids. The AweSun official
`awesun-mcp-server.exe` is not the UIA engine and is not required.

For temporary interactive access, a current fastcode and verification code can
open `desktop` and `file` sessions. **In `awesun-cli` 1.0.9, `--fastcode`
rejects `cmd` and `forward`**; the full Computer Use workflow therefore needs a
bound device. Bind the test machine to the account, configure a host access
password in the Windows client (`设置 → 安全 → 访问密码`, or depending on the
client version `设置 → 本机信息 → 无人值守模式 → 访问密码验证`), and connect by
`--remote-id`. The bound-device path supports `cmd`, `file` and `forward`; the
same account alone still requires that access password.

Device-list state can be stale. If the Windows client shows online but
`awesun-cli device ls` says offline, run `awesun-cli config clean-cache` and
query again before reporting the device as offline.

## 3. Session types

| Need | Session type | Notes |
|------|--------------|-------|
| Run the bootstrap and Windows commands | `cmd` | Must be checked against the interactive desktop; UIA engine access depends on it |
| Upload test builds, bootstrap files or downloaded logs | `file` | `--local` must be an existing directory; poll transfers to `finished` |
| Expose Windows-MCP loopback port to the Linux host | `forward` | Local port is dynamic; no channel deletion, reconnect to reset |
| Initial visual/recovery inspection | `desktop` | Fallback only; it has no UIA tree |
| Linux/macOS shell targets | `ssh` | Outside this Windows-focused workflow |

The verification-code path is limited to `desktop`/`file` in this CLI version;
the `cmd` and `forward` rows require the bound-device path.

## 4. First setup

1. On the Linux host, inspect `awesun-cli login status` and
   `awesun-cli session ls`. If a device is reported offline while the Windows
   client says online, run `awesun-cli config clean-cache` and retry.
2. Connect the Windows `cmd` session using `--remote-id` and the target's host
   access password. Use `--fastcode` only for `desktop`/`file` sessions.
3. Upload `windows/requirements.json` and `windows/bootstrap.ps1` to a temporary
   directory on Windows. From the `cmd` session run:

   ```powershell
   powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\path\to\windows\bootstrap.ps1 -Mode Check
   ```

   The JSON result identifies the uv, Python/package, config, task, port and
   interactive-desktop state. If the engine is missing, ask for approval and
   run `-Mode Install`. The install is persistent: it registers the
   `windows-mcp-server` ONLOGON task, writes the config and starts the server.
   Use `-Unattended` only for a dedicated test rig.

   Do not rely on bare `uvx windows-mcp serve` for the pinned setup. If uv's
   default Python is 3.13, it resolves Windows-MCP 0.8.5 instead of 0.9.1, and
   the server lacks `ControlStatus`. For a transient manual instance, pin
   both:

   ```sh
   uvx --python 3.14 --from windows-mcp==0.9.1 windows-mcp serve \
     --transport streamable-http --host 127.0.0.1 --port 8000
   ```

   A bare `uvx` instance also has no auth key, tool exclusions, or persistent
   task.

4. After the server is running, connect an AweSun `forward` session:

   ```sh
   awesun-cli forward config <forward_session_id> \
     --channels '[{"channel_id":"windows-mcp","address":"localhost","port":8000}]'
   ```

   Read the assigned **local port** from the returned table. Do not assume it
   is 8000; AweSun assigns it dynamically. In the first live validation,
   forwarding to `127.0.0.1:8000` failed with an `exec` error, while
   `localhost:8000` worked on the same port.

   A later live session saw the same `exec` error for `localhost:8000` while
   Windows-MCP was listening, but `localhost:8001` and `localhost:9000`
   configured. Disconnecting/reconnecting the forward session and restarting
   the local daemon did not clear it, and a temporary Windows relay from 8001
   to 8000 reached the engine. Treat this as an AweSun forward-state issue,
   not proof that the engine is down.

5. Copy the Windows config to a private local file without printing its
   content (the config contains `server.auth_key`), or transfer it with an
   AweSun file session. See `windows-mcp.md` for the no-output command. The
   local adapter accepts the config directly through `--auth-key-config`.

6. From the skill base directory, run the doctor:

   ```sh
   export WINDOWS_MCP_URL='http://127.0.0.1:<local_port>/mcp/'
   export WINDOWS_MCP_AUTH_KEY_CONFIG="$HOME/.config/use-remote-windows/windows-mcp.toml"
   uv run scripts/remote_windows.py doctor
   ```

   `ready: true` requires logged-in AweSun, an authenticated MCP connection
   and the required tools. The bootstrap Check separately verifies the pinned
   Windows-MCP package version. If it is false, stop and fix the dependency.
   Do not downgrade to a screenshot-only flow and call the task complete.

## 5. UIA-first loop

The default observation command is:

```sh
uv run scripts/remote_windows.py call Snapshot --args '{"use_vision": false}'
```

It returns the desktop/window state and the UIA-derived interactive element
list without sending a screenshot. Use `Screenshot` or
`awesun-cli session screenshot` only when UIA is unavailable or the question is
visual. The adapter saves image content to local files and returns paths.

1. **Observe:** read a fresh `Snapshot`; note the active window, focused
   element, labels and enabled/offscreen state.
2. **Decide:** choose labels from that snapshot. A label from an older snapshot
   is stale.
3. **Act:** use Windows-MCP tools (`Click`, `Type`, `Scroll`, `Move`,
   `Shortcut`, `App`, `WaitFor`, ...). `Click` and `Type` resolve labels to
   coordinates and inject input; they do not call UIA invoke/value patterns
   directly. `Type` may use UIA value patterns internally for field readback or
   clearing. Record the actual tools used.
4. **Verify:** call `Snapshot` again or `WaitFor` with a condition, and read the
   application trace when one exists. For `enable-touchpad`, read
   `%APPDATA%\enable-touchpad\enable-touchpad-webview.ndjson` after actions
   involving focused-WebView2 fallback behavior.
5. **Close:** disconnect the `cmd`, `file` and `forward` sessions and run
   `awesun-cli stop-daemon`. Windows-MCP stays installed and running because it
   is the required engine; remove it only if the user asks.

## 6. Evidence and limits

- Report whether a result came from Windows-MCP `Snapshot`, `Screenshot`, the
  application trace or an AweSun desktop fallback. Do not claim strict UIA
  Pattern execution when the engine actually injected input.
- UIA labels are valid only for the snapshot that produced them; re-read after
  each action.
- Reading a password field or printing an auth key is prohibited. The auth key
  is a bearer token; copy it through a private file.
- UIPI can block control of higher-integrity windows. Do not auto-elevate;
  report the block.
- Windows-MCP actions are injected input. The project's exit guard rejects
  `LLKHF_INJECTED`; low-level CapsLock, hook and precision-touchpad validation
  still requires a virtual USB HID (for example QEMU) or real hardware.
- WebView2 may expose a sparse UIA tree. Use targeted `Snapshot` regions and
  the application's own trace; add a test-only CDP observer later if needed.
- If the `cmd` session is not on the interactive desktop or the MCP tool checks
  fail, stop and report the gate rather than silently switching to visual
  guesswork.

## 7. Field notes from the live validations

- With `awesun-cli` 1.0.9 and AweSun Windows client 16.8.0.34767, `--fastcode`
  produced `session connect type must be one of: desktop, file` for `cmd` and
  `forward`. `--remote-id` with the host access password accepted both.
- `awesun-cli config clean-cache` resolved a stale offline state while the
  Windows machine was online.
- A server started by bare `uvx windows-mcp serve` used uv's Python 3.13.9 and
  resolved Windows-MCP 0.8.5 (`windows_mcp-0.8.5.dist-info` in the uv cache).
  It exposed the expected core tools but lacked `ControlStatus`, so the
  adapter correctly reported `ready: false`. Pinning Python 3.14 and 0.9.1 is
  required.
- After uv's default Python was raised to 3.14, a bare `uvx` instance resolved
  Windows-MCP 0.9.1 and passed the adapter's `doctor` (`ready: true`), exposing
  `ControlStatus` and returning a read-only `Snapshot`. It remained a manual
  diagnostic instance: no auth key, config, ONLOGON task or default tool
  exclusions. The bootstrap Check, after fixing its missing-task crash,
  correctly reported `ready: false`.
- In the first pass, forwarding the Windows-MCP port required the target
  address `localhost`; `127.0.0.1:8000` failed although the server bound that
  address. In the second pass, `localhost:8000` itself failed with the same
  `exec` error while `localhost:8001` and `localhost:9000` configured. A
  temporary Windows relay bridged the working 8001 channel to port 8000.
- `session exec` can block or lose output for large or long-running commands
  (`tasklist`, `netstat`, long PowerShell probes). Use short commands, write
  structured diagnostics to files, and pull those files through a `file`
  session. If a command times out and the session stops responding, disconnect
  and reconnect it. File transfers are asynchronous: poll to `finished` before
  running an uploaded script, and expect a local directory upload to appear as
  a named subdirectory under the remote parent path.
