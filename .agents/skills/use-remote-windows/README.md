# use-remote-windows

Project-local Agent Skill for controlling a remote Windows machine through
AweSun (`awesun-cli`). It is a private fork of
[`OrayDev/awesun-cli-skill`](https://github.com/OrayDev/awesun-cli-skill)
v1.0.6 (MIT) and keeps the upstream command reference guides and coordinate
helper.

DSH loads it from this repository's `.agents/skills/use-remote-windows/`
directory; no global profile change is needed.

## Status

This is the initial guide-and-reference stage. The upstream `awesun-cli`
commands and coordinate helper work today. The Windows-side UIA helper and the
local orchestration runner are the next implementation step and are not
included yet. Read `SKILL.md` before using the skill and do not claim UIA
verification until that helper has been tested on the target Windows machine.

## Contents

| Path | Purpose |
|------|---------|
| `SKILL.md` | Entry point: scope, remote prerequisites, default loop, hard rules and reference map |
| `references/remote-windows-guide.md` | Remote Windows checklist, session types, UIA-first contract and engine choices |
| `references/*-guide.md` | Upstream `awesun-cli` scenario references |
| `scripts/coordinates.py` | Upstream pixel-to-normalized coordinate helper |
| `UPSTREAM.md` | Upstream repository, base commit and fork changes |
| `LICENSE` | Upstream MIT license and copyright notice |

## Remote Windows in one sentence

The remote Windows side needs a running AweSun GUI client with remote-control
and file-transfer permission on an unlocked interactive desktop, plus the
Windows PowerShell 5.1 UIA assemblies that are already built into Windows.
WebView2 Runtime is needed for the Tauri test build. Python and Windows-MCP are
optional and only for the later engine path. The AweSun official MCP server is
not required for UIA.

## Quick start

1. Verify the controller on the Linux host: `awesun-cli login status` and
   `awesun-cli session ls`.
2. Read `SKILL.md` and confirm the remote Windows checklist in
   `references/remote-windows-guide.md`.
3. Use a `cmd` session for read-only Windows probes, a `file` session to upload
   a test build, and a `desktop` session only for visual fallback.
4. Disconnect sessions and run `awesun-cli stop-daemon` when done.

The CLI install prerequisite remains:

```bash
npm install -g @aweray/awesun-cli
```

## Upstream

See `UPSTREAM.md` for the upstream commit and the complete modification record.
Upstream references are retained under `references/`; this repository's
UIA-first policy lives in `SKILL.md` and
`references/remote-windows-guide.md`.
