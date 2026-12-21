---
name: use-remote-windows
description: "通过 AweSun(向日葵) 远程操作 Windows 的项目级工作流：远程环境准备、awesun-cli 会话/文件/命令/端口转发，以及 UIA-first 的观察-结构化动作-验证循环与截图兜底。适用于远程 Windows 控制、Windows 应用测试、UI 自动化与远程测试机管理。"
version: "0.1.0"
---

# Use Remote Windows

Project-owned fork of the MIT-licensed `OrayDev/awesun-cli-skill` v1.0.6,
renamed and reshaped for remote Windows computer use. The upstream command
references and coordinate helper are retained. See `UPSTREAM.md` for the base
commit and modification record; `LICENSE` contains the upstream license.

## Scope

- The Linux-side controller is the optional headless `@aweray/awesun-cli`
  package. The Windows target runs the AweSun GUI client.
- The AweSun desktop session is a video/input stream. It does not expose
  Windows UI Automation. Structured UIA observation requires a helper running
  on the Windows host in the active interactive user session.
- This skill is a workflow and reference bundle, not an MCP server. A project
  runner may wrap it later; for now the CLI commands are executed directly.

## Implementation status

The upstream `awesun-cli` references and coordinate helper work today. The
Windows-side UIA helper and local orchestration runner are not bundled yet.
Use this guide for safe preparation and probes; do not claim UIA observation
or UIA-based verification until that helper exists and has been tested on the
target machine. Screenshot and coordinate actions must be reported as such.

## Remote Windows prerequisites

Before asking for a new fastcode and verification code, confirm:

- The AweSun Windows GUI client is installed, running, and permits remote
  control, keyboard/mouse, clipboard sync and file transfer. Keep the client
  in the tray and keep a real interactive, unlocked user desktop available.
  A locked screen, a disconnected session, or Windows session 0 is invalid.
- Windows PowerShell 5.1 (`powershell.exe`) is available and can load the
  built-in `UIAutomationClient` and `UIAutomationTypes` assemblies. No
  "accessibility mode" setting is involved.
- WebView2 Runtime is present for Tauri test builds (usual on Windows 11).
- The latest test package is uploaded with a `file` session; the target user
  does not need to fetch it manually.
- Only if Windows-MCP is chosen as the engine: Python 3.14+, uv/uvx and the
  `windows-mcp` package, launched inside the same interactive desktop. This
  is not needed for the initial PowerShell probe.
- The AweSun official `awesun-mcp-server.exe` is not the UIA helper and is not
  required here. Never put account names, device IDs, passwords, or one-time
  codes in this repository.

See `references/remote-windows-guide.md` for the full checklist, commands,
engine choices and the observation/action/verification contract.

## Default workflow

1. **Verify the controller:** run `awesun-cli login status` and inspect
   `awesun-cli session ls`. Use `-o json` for machine-readable output.
2. **Connect the narrowest session needed:**

   | Need | Session type |
   |------|--------------|
   | Windows command execution / UIA helper | `cmd` |
   | Visual checks and screenshot fallback | `desktop` |
   | Upload/download of test builds or helpers | `file` |
   | Loopback tunnel for an HTTP/MCP engine | `forward` |

   Temporary assistance uses `--fastcode <code>` and the current verification
   code. A bound device uses `--remote-id <id>` with the host access password
   or a credential cached by `device grant`. `--interactive` applies only to
   `--fastcode`. Never persist credentials in the repository.
3. **Probe before acting:** if using `cmd`, verify that it executes in the
   same interactive desktop that the user sees, then run read-only checks for
   PowerShell and UIA. Do not send input during the probe.
4. **Observe structured state first:** prefer a filtered UIA snapshot over a
   screenshot. Take a screenshot only when the target has no usable UIA data,
   for visual-only checks, or when verification fails. When the UIA helper is
   not available, say so explicitly.
5. **Decide with structured actions:** target elements by IDs from the latest
   snapshot only. Every action should carry an expectation to check afterward.
6. **Execute in fallback order:** UIA Pattern (`Invoke`, `Value`, `Selection`,
   `Toggle`, `ExpandCollapse`, `Scroll`, `SetFocus`) first; Windows-side
   `SendInput` only when no pattern applies; `awesun-cli desktop` mouse/keyboard
   last.
7. **Verify and collect evidence:** re-read the UIA state, wait for the expected
   condition, and read application logs/traces when available. For
   `enable-touchpad`, the WebView fallback trace at
   `%APPDATA%\enable-touchpad\enable-touchpad-webview.ndjson` is additional
   evidence. Screenshot only as a visual check or fallback.
8. **Clean up:** disconnect every session you opened and run
   `awesun-cli stop-daemon` after the headless workflow.

## Non-negotiable rules

- Do not claim that UIA, UIA patterns, or structured verification were used
  until the Windows helper is installed and a snapshot has actually been read.
- Do not begin with a screenshot when a structured observation channel is
  available. Vision is a fallback, not the default observation layer.
- UIA element IDs are valid only for the snapshot that produced them. Re-read
  state after every action; do not act on stale references.
- UIA and injected `SendInput`/AweSun input are not proof of the physical input
  path. The exit guard rejects `LLKHF_INJECTED`; test the low-level CapsLock,
  hook and precision-touchpad paths with a virtual USB HID or real hardware.
- Do not auto-elevate. UIPI may block control of higher-integrity windows; report
  the block instead of claiming success. Never read password controls.
- Treat destructive commands, shutdown/restart, app installation, persistent
  services and unattended device binding as actions that need the user's
  explicit approval.
- Never use a second LLM agent (for example Windows-Use) as the default engine
  in this loop; the DSH agent is the planner and must keep the action/verification
  trace visible.
- Keep the Windows helper transient during early work. Leave no service, helper
  process, scheduled task or uploaded credential behind unless the user asks
  for it.

## Reference map

Load only the reference needed for the current task:

| Task | Reference |
|------|-----------|
| Remote Windows setup, UIA-first loop and engine choices | `references/remote-windows-guide.md` |
| Account and authentication | `references/account-guide.md` |
| Device discovery, power control and grants | `references/device-guide.md` |
| Target resolution and connection credentials | `references/connection-guide.md` |
| Desktop screenshot, mouse and keyboard operations | `references/desktop-guide.md` |
| File browse and transfer | `references/file-guide.md` |
| Windows `cmd` / Linux or macOS `ssh` execution | `references/remote-exec-guide.md` |
| Loopback port forwarding | `references/port-forwarding-guide.md` |
| Visual element locating and normalized coordinates | `references/ui-locator.md`, `references/ui-patterns.md`, `scripts/coordinates.py` |

The upstream references cover raw `awesun-cli` operations. This file and
`remote-windows-guide.md` add the project's UIA-first policy on top.
