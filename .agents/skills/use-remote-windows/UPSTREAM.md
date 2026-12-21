# Upstream provenance

This directory is a modified fork of the MIT-licensed AweSun CLI Agent Skill.

| Field | Value |
|-------|-------|
| Upstream repository | https://github.com/OrayDev/awesun-cli-skill |
| Upstream skill version | 1.0.6 (from the upstream `SKILL.md` frontmatter) |
| Base commit | `3f54475aef189a013822e2600368de2325ea3542` |
| Base commit date | 2026-10-28 |
| Upstream license | MIT; see `LICENSE` |

The upstream project had no tags at fork time; `3f54475` was the `main` head
and is the exact version previously vendored into this repository.

## Changes from the upstream base

- Renamed the skill from `awesun-cli` to `use-remote-windows`.
- Replaced the upstream `SKILL.md` entry point with this project's UIA-first
  remote Windows workflow and safety rules.
- Replaced the upstream `README.md` with a fork overview.
- Added `references/remote-windows-guide.md` with the remote Windows
  prerequisites, session checks, target action/verification contract and engine
  choices.
- Added `references/windows-mcp.md`, `references/field-notes.md`,
  `windows/requirements.json`, `windows/bootstrap.ps1`, the Linux-side
  bootstrap helper at `scripts/bootstrap_remote_windows.py` and the local MCP
  adapter at `scripts/remote_windows.py`; Windows-MCP is now the required UIA
  engine rather than an optional choice.
- Added offline adapter/helper tests and mock-MCP integration tests under
  `tests/`.
- Added this `UPSTREAM.md` modification record.
- Kept the upstream reference guides under `references/` and the coordinate
  helper at `scripts/coordinates.py` unchanged.

The upstream scenario references are still useful as raw `awesun-cli` command
documentation, but the default workflow now lives in the project-owned files.

## Updating

This is no longer a vendor mirror. Do not overwrite the directory wholesale
from upstream:

1. Review upstream changes against the base commit.
2. Merge relevant CLI reference updates deliberately.
3. Preserve the project-owned `SKILL.md`, `README.md`, `UPSTREAM.md`,
   `references/remote-windows-guide.md`, `references/windows-mcp.md`,
   `references/field-notes.md`, `windows/requirements.json`,
   `windows/bootstrap.ps1`, `scripts/bootstrap_remote_windows.py`,
   `scripts/remote_windows.py` and `tests/`, or adapt them in the same change.
4. Keep `LICENSE` and copyright notices intact.
