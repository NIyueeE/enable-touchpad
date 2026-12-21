# Remote Windows guide

This guide is the manual fallback and action-loop reference. The canonical
bootstrap path is the helper in `SKILL.md`. Windows-MCP is a hard dependency
for the UIA/action engine and AweSun is the hard dependency for transport. See
`windows-mcp.md` for the engine version, bootstrap details, authentication and
failure matrix.

## 1. What runs where

| Host | Component | Role |
|------|-----------|------|
| Linux DSH container | `awesun-cli` | Login, sessions, Windows `cmd`, file transfer, loopback forward |
| Linux DSH container | `scripts/remote_windows.py` | Local MCP adapter (`doctor`, `tools`, `call`) |
| Linux DSH container | DSH agent | Reads structured state, chooses actions, verifies results |
| Windows target | AweSun GUI client | Remote-control endpoint in the tray |
| Windows target | Windows-MCP 0.9.1 (Python 3.14+) | Required UIA/snapshot, action and screenshot engine |
| Windows target | Target application | The app under test |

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
     --channels '[{"channel_id":"windows-mcp-01","address":"localhost","port":8000}]'
   ```

   Read the assigned **local port** from the returned table. Do not assume it
   is 8000; AweSun assigns it dynamically. Use `localhost` as the target
   address. Observed target/channel quirks and recovery notes are in
   `field-notes.md`; the helper tries the equivalent `localhost.` fallback, and
   a forward error is not proof that the engine is down. Reconnecting a forward
   session can restore prior channel mappings as local listeners; prefer
   probing those before configuring a new channel, and use a fresh channel id
   for a genuinely new mapping. The helper automates this restored-listener
   check.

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
   When the bootstrap helper has produced a state file, the adapter can instead
   be run with `--state-file`.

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
   application trace when the consuming project's `AGENTS.md` defines one.
5. **Release and hand off:** before the first input action, announce that remote
   input is starting and ask the user to keep hands off the shared desktop.
   After verifying completion, stop input, remove transient dialogs or windows
   created solely for the test, and restore the pre-task foreground window when
   practical. Verify the handoff with a fresh `Snapshot`; then say explicitly
   in the user's language that the task is complete, input has stopped and
   desktop control is released. No further injected input may follow until the
   user asks for more work. Say whether the AweSun sessions and Windows-MCP are
   kept running for follow-up.
6. **Close:** when the user requests cleanup, disconnect the `cmd`, `file` and
   `forward` sessions and run `awesun-cli stop-daemon`. Windows-MCP stays
   installed and running because it is the required engine unless the user asks
   to remove or stop it.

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
- Windows-MCP actions are injected input. Applications that filter injected
  events need virtual hardware (for example a USB HID) or real input for that
  validation; see the consuming project's `AGENTS.md` for application-specific
  constraints.
- WebView2 may expose a sparse UIA tree. Use targeted `Snapshot` regions and
  the application's own trace; add a test-only CDP observer later if needed.
- If the `cmd` session is not on the interactive desktop or the MCP tool checks
  fail, stop and report the gate rather than silently switching to visual
  guesswork.

## 7. Environment observations

See `field-notes.md` for observed AweSun/Windows-MCP version behavior, session
and file-transfer limits, forward-state quirks and live validation history.
