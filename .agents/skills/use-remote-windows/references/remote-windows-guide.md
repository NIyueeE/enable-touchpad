# Remote Windows guide

This is the initial project-specific guide for using AweSun to control a
remote Windows desktop. It adds an accessibility-first contract on top of the
upstream `awesun-cli` command references. The Windows-side UIA helper and the
local orchestration runner are not implemented in this skill yet; the sections
below describe the target loop and the checks that must pass before claiming
UIA support.

## 1. What runs where

| Host | Component | Role |
|------|-----------|------|
| Linux DSH container | `@aweray/awesun-cli` | Connection, session, file, command and port-forward transport |
| Linux DSH container | DSH agent | Reads structured state, chooses actions, verifies results |
| Windows target | AweSun GUI client | Remote-control endpoint users see in the tray |
| Windows target | Windows PowerShell 5.1 + UIAutomation | Reads and invokes Windows UI Automation controls |
| Windows target | Test app (for example `enable-touchpad.exe`) | Target of the test loop |
| optional | Windows-MCP plus Python 3.14+ and uv/uvx | Alternative UIA/screenshot/app engine |
| optional | `awesun-cli forward` | Maps a Windows loopback HTTP engine port to the Linux host |

The `desktop` session is a remote video and injected-input stream. It has no
access to the target's UI Automation tree. UIA must be read by code running on
the Windows host. A Windows service or other session-0 process cannot see the
user's interactive desktop for this purpose.

## 2. Remote Windows checklist

Use this list before requesting a fresh fastcode and verification code.

### Required for the initial PowerShell UIA path

- **AweSun Windows GUI client** is installed, running, and visible in the
  notification area. Remote control, keyboard/mouse, clipboard synchronization
  and file transfer are allowed. If the client has separate remote-command or
  file-transfer switches, allow them as well.
- **An interactive, unlocked user desktop** is active. Do not test from the
  lock screen, a disconnected session, a screen-saver lock, or session 0.
  Keep the machine awake for the duration of the test.
- **Windows PowerShell 5.1** is available as `powershell.exe` and can load the
  built-in `UIAutomationClient` and `UIAutomationTypes` assemblies. Verify with:

  ```powershell
  Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes
  [System.Windows.Automation.AutomationElement]::RootElement.Current.Name
  ```

  Windows PowerShell 5.1 is the safe default. PowerShell 7 may not be able to
  load these .NET Framework UIA assemblies without extra setup.
- **No accessibility-mode switch is required.** UI Automation is built into
  Windows. Inspect.exe, Accessibility Insights, C# and FlaUI are optional
  debugging aids, not prerequisites.
- **No administrator elevation is required for ordinary applications.** The
  helper runs as the logged-in user. An elevated target is blocked by UIPI;
  do not start the helper elevated by default.
- **WebView2 Runtime** is present for Tauri builds. Windows 11 normally ships
  it; install Microsoft Edge WebView2 Runtime only if launching the app reports
  that it is missing.
- The **latest test build** is available for upload. It is unsigned, so the
  first launch may show a SmartScreen prompt. Close older instances of
  `enable-touchpad` before testing to avoid tray or keyboard-hook conflicts.
- The target machine is reachable through AweSun. Temporary assistance needs a
  current **fastcode and verification code**; a later unattended setup needs
  the device bound to the account and an access password cached by the official
  CLI, not by this repository.

### Optional, only when selecting Windows-MCP as the engine

- Python 3.14+.
- `uv` and `uvx`.
- The `windows-mcp` package.
- The MCP server must run inside the same interactive user session as the
  target application, not as a Windows service. It should listen on loopback;
  `awesun-cli forward` can map that port to the Linux host for the duration of
  a test.
- Windows-MCP exposes broad app and shell tools. The project runner must limit
  its tool allowlist and keep the action log; do not expose every tool to a
  remote-facing listener.

The official AweSun `awesun-mcp-server.exe` is not required. It exposes AweSun
remote-control capabilities, not the Windows UIA tree. Windows-Use is also not
the default engine here: it embeds another LLM agent and would hide the
decision/verification loop from DSH.

## 3. Session types and their limits

| Need | Session type | Notes |
|------|--------------|-------|
| UIA helper commands, Windows `cmd`/PowerShell | `cmd` | Verify it runs in the interactive user desktop and can see the same foreground window as the user |
| Screenshot, mouse and keyboard fallback | `desktop` | No UIA tree; coordinates are normalized 0.0–1.0 |
| Upload/download files and test builds | `file` | `--local` must be an existing directory; poll transfer status to `finished` |
| Expose a Windows loopback HTTP/MCP service locally | `forward` | Local port is assigned dynamically; no channel deletion; reconnect to reset |
| Linux/macOS command sessions | `ssh` | Outside this Windows-focused workflow |

`--fastcode` is for temporary assistance and prompts for the target's
verification code. `--remote-id` is for a bound device and uses the host access
password (or credentials cached by `device grant`). `--interactive` is only a
`--fastcode` option. Do not assume one verification code can open several
session types concurrently; test that explicitly. A bound device is the
long-term way to avoid repeated codes and to keep `cmd` and `forward` sessions
available together.

## 4. First connection: read-only probe

Run these checks before using any action:

1. On the Linux host, run `awesun-cli login status` and
   `awesun-cli session ls`.
2. Open a `cmd` session for Windows. Record whether this succeeds and whether
   the same verification code can also open `desktop`, `file` or `forward`.
3. In the `cmd` session, inspect the session and PowerShell:

   ```cmd
   whoami
   query session
   powershell.exe -NoProfile -Command "$PSVersionTable.PSVersion"
   ```

4. Confirm UIA assemblies load inside that same session:

   ```cmd
   powershell.exe -NoProfile -Command "Add-Type -AssemblyName UIAutomationClient,UIAutomationTypes; [System.Windows.Automation.AutomationElement]::RootElement.Current.Name"
   ```

5. Do not send keyboard or mouse input yet. With the UIA helper (once
   implemented), read only the foreground window and compare its title and
   bounds with the `desktop` screenshot. If they differ, the `cmd` process is
   probably not on the interactive desktop; stop and report that.
6. Record the target OS, the interactive-session result, UIA availability and
   the screenshot resolution. These values determine whether the UIA loop can
   proceed. If only the video path works, label the test as screenshot-based.

## 5. Target observation, action and verification contract

### Observation

The default observation is a compact UIA snapshot, not an image:

- Foreground window title, process name, class, bounds, DPI/monitor;
  currently focused element.
- Elements include a snapshot-local id, ControlType, Name, AutomationId,
  BoundingRectangle, IsEnabled, IsOffscreen, IsKeyboardFocusable,
  HasKeyboardFocus and the UIA Patterns they support.
- Limit traversal to the target window and a bounded depth/node count. Drop
  invisible and disabled nodes by default; keep them only for explicit state
  assertions or debugging.
- Never read password controls. Redact secrets in results and logs.
- Use UIA cache requests where practical and set timeouts; a hung target app
  must not hang the whole runner.

Take a screenshot only when UIA is unavailable or inadequate (visual-only
checks, custom-drawn controls, games, canvas, a broken UIA tree), or when a
verification assertion fails. If a snapshot is unavailable, say so rather than
presenting a screenshot guess as UIA data.

### Decision

The DSH agent is the decision maker. The target action contract is a small,
fixed JSON vocabulary. For example:

```json
{"action": "invoke", "target": "e12", "expect": {"window": "enable-touchpad"}}
{"action": "set_value", "target": "e18", "text": "15"}
{"action": "focus", "target": "e18"}
{"action": "key", "keys": ["ctrl", "s"]}
{"action": "wait_for", "condition": {"element": "e20", "enabled": true}, "timeout_ms": 3000}
```

Element ids are valid only for the snapshot that produced them. The runner
must reject an id that is not present in the latest snapshot, and re-read state
after every action.

### Execution

Use the following order and record which path ran:

1. UIA Pattern: `InvokePattern`, `ValuePattern`, `SetFocus`,
   `SelectionItemPattern`, `TogglePattern`, `ExpandCollapsePattern` or
   `ScrollPattern` as applicable.
2. Windows-side `SendInput` using the element's rectangle or explicit screen
   coordinates. Verify the target window is foreground and the element still
   exists before injecting. If the helper declares Per-Monitor DPI Awareness
   V2, rectangles and coordinates are consistent across monitors.
3. `awesun-cli desktop` keyboard/mouse at normalized screen coordinates. This
   is the final fallback because it has no element semantics and cannot check
   focus or stale state as precisely.
4. Screenshot plus visual coordinate selection only when no structured target
   can be obtained. Record this as a visual fallback.

### Verification

Every action needs an expectation and a post-action observation:

- Re-read UIA and wait for the expected window, element, focus or value state.
- Return a before/after diff or a structured failure, not just "clicked OK".
- For `enable-touchpad`, also read
  `%APPDATA%\enable-touchpad\enable-touchpad-webview.ndjson` after the action
  when the behavior involves the focused-WebView2 fallback. This trace is
  stronger evidence than a screenshot for the internal state machine.
- Capture a screenshot only for visual checks, when UIA has no relevant
  information, or after a failed assertion. Keep it out of the normal loop.
- Report exactly what was verified, by which channel, and any remaining
  uncertainty.

### Cleanup

Disconnect sessions that were opened for the test and run
`awesun-cli stop-daemon`. Stop transient helpers. Do not leave a persistent
agent, scheduled task, service or uploaded credential on the target unless the
user explicitly asks for one.

## 6. Engine choices

### Initial path: Windows PowerShell 5.1 UIA helper

This is the lowest-setup path. A read-only PowerShell probe can be uploaded and
run through a `cmd` session without installing Python or a service. Once the
probe proves that the `cmd` session sees the interactive desktop, add actions
in the same helper and verify them against a small test app first.

Status: **not implemented yet**. The next implementation step is a read-only
snapshot and self-test that returns structured JSON and compares the
foreground window with the desktop session.

### Optional long-term engine: Windows-MCP

Windows-MCP is the preferred ready-made engine if broader UIA coverage is
needed after the probe. It already supplies UIA snapshots, clicking, typing,
scrolling, app launch and screenshots. It requires Python 3.14+ and uv/uvx on
the Windows side. Prefer a local runner speaking to its loopback HTTP endpoint
over adding a global DSH MCP profile entry; if a DSH MCP entry is desired, that
is a separate profile change requiring the user's approval. `awesun-cli
forward` provides the temporary tunnel.

### Visual fallback

Screenshot/OCR/coordinate control remains the fallback for applications with
no accessible tree. It is not the primary observation layer. The existing
`desktop-guide.md`, `ui-locator.md`, `ui-patterns.md` and `coordinates.py`
remain useful for that fallback.

## 7. Hard limits

- **Physical input cannot be emulated by this stack.** UIA patterns,
  `SendInput`, AweSun input injection and Windows-MCP do not produce the
  physical key events the low-level keyboard hook checks. The project's exit
  guard rejects `LLKHF_INJECTED`. Settings UI checks and trace collection are
  valid; real CapsLock, hook and precision-touchpad validation needs a virtual
  USB HID (for example QEMU) or real hardware.
- **UIPI and elevation.** A normal-integrity helper cannot activate controls
  in an elevated window. Report the block rather than trying to bypass it.
- **Unreliable target apps.** UIA calls can time out or return stale elements;
  run them with bounded timeouts and re-read after an action. Some WebView2
  content may expose little or no useful UIA information; add a test-only
  WebView2 CDP observer if needed.
- **Secrets.** Do not write account names, device IDs, verification codes,
  access passwords or tokens into the repository, traces or notes. The
  official CLI owns its credential cache.
- **Session assumptions.** The `cmd` session's interactive-desktop access and
  concurrent session-type behavior are not verified yet. Treat them as gates,
  not facts.
