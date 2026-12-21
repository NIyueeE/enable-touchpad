# use-remote-windows

Agent Skill for controlling a remote Windows machine through AweSun
(`awesun-cli`). It is a private fork of
[`OrayDev/awesun-cli-skill`](https://github.com/OrayDev/awesun-cli-skill)
v1.0.6 (MIT); the upstream command references and coordinate helper are kept.
DSH loads it from this repository's `.agents/skills/use-remote-windows/`
directory.

## Dependency contract

The full Computer Use profile treats these as Windows-side hard dependencies:

- AweSun Windows GUI client (transport endpoint)
- Windows-MCP 0.9.1 (UIA/action engine), pinned in
  `windows/requirements.json`
- Python 3.14+, installed and managed by `uv` during bootstrap
- an unlocked interactive Windows desktop (not a service or session 0)

The AweSun official `awesun-mcp-server.exe` and a custom PowerShell UIA helper
are not required. File-transfer-only or command-only work can still use
`awesun-cli` without Windows-MCP; the UIA-driven workflow refuses to run
without it. Application-specific prerequisites and verification paths belong in
the consuming repository's `AGENTS.md`.

## Dependency declarations

- The Linux scripts are PEP 723 inline-metadata scripts run with `uv run`; the
  skill has no Python project file or lockfile. The bootstrap helper and its
  test use only the standard library; the adapter and its test pin
  `mcp==2.4.0`.
- Windows dependencies live in `windows/requirements.json`. The PowerShell
  bootstrap runs `uv python install 3.14` and
  `uv tool install --python 3.14 --force windows-mcp==0.9.1`; the ONLOGON task
  starts the installed `windows-mcp.exe`, not `uv run`.

## Contents

| Path | Purpose |
|------|---------|
| `SKILL.md` | Entry point: bootstrap contract, action loop, hard rules |
| `scripts/bootstrap_remote_windows.py` | Linux-side preflight/prepare/install helper, including restored-forward probing, and state file |
| `scripts/remote_windows.py` | Local MCP adapter (`doctor`, `tools`, `call`) |
| `references/remote-windows-guide.md` | Manual connection/UIA procedure and cleanup |
| `references/windows-mcp.md` | Engine pin, bootstrap, auth, tool policy, failures |
| `references/field-notes.md` | Environment observations, implementation and validation history |
| `windows/requirements.json` | Pinned Windows-MCP version, Python version, tools and transport |
| `windows/bootstrap.ps1` | Windows `-Mode Check` / approved `-Mode Install` bootstrap |
| `scripts/coordinates.py` | Upstream pixel-to-normalized coordinate helper |
| `tests/` | Offline adapter and helper tests, plus mock-MCP integration tests |
| `references/*-guide.md` | Upstream `awesun-cli` scenario references |
| `UPSTREAM.md` | Upstream repository, base commit and fork changes |
| `LICENSE` | Upstream MIT license and copyright notice |

## Quick start

Run the commands with this skill's directory as the working directory.

1. Make the host access credential available without putting it in chat or the
   repository. Either let the user place it in a 0600 file at
   `~/.config/use-remote-windows/awesun-host-access.key` (or pass
   `--host-access-file <path>`), or use a credential already saved with
   `awesun-cli device grant` and add `--use-saved-grant`. A bound device is
   required; `--fastcode` cannot open the `cmd` and `forward` sessions needed
   here.

2. Preflight the target:

   ```sh
   uv run scripts/bootstrap_remote_windows.py preflight --remote-id <remote-id>
   ```

3. Stage the Windows bootstrap, run Check and follow its `next_action`. The
   helper probes a working AweSun forward listener restored by the new session
   before creating a fresh tunnel; if the engine is not ready it reports
   `install_required` without forcing a broken forward:

   ```sh
   uv run scripts/bootstrap_remote_windows.py prepare --remote-id <remote-id>
   ```

4. Only after the user explicitly approves provisioning, install or start the
   managed engine and task. When Check is already ready, this only refreshes
   verification and state:

   ```sh
   uv run scripts/bootstrap_remote_windows.py install --user-approved-install
   ```

5. Verify the engine and take a read-only observation:

   ```sh
   uv run scripts/remote_windows.py doctor
   uv run scripts/remote_windows.py call Snapshot --args '{"use_vision": false}'
   ```

   With a non-default state file, pass `--state-file <path>` to the adapter.
   Pass the same `--state-file`, `--host-access-file` or `--use-saved-grant`
   options to later helper commands when not using defaults.
   The adapter's PEP 723 metadata pins the local MCP client SDK (`mcp==2.4.0`);
   `uv run` resolves it without changing the system Python environment.

The helper writes one state file per target at
`~/.config/use-remote-windows/state.json` by default. It contains session ids,
the staging files, the Check result, the forward port, the install outcome and
the private config path, never the host access password or Windows-MCP bearer
key. Follow its `next_action` field.

## Human handoff

Injected clicks and keystrokes act on the shared interactive desktop. Before
the first input action, the agent announces that remote input is starting.
After verifying completion it stops input, removes transient test UI, restores
the previous foreground window when practical, and explicitly announces that
input has stopped and desktop control is released. No more injected input is
sent until the user asks for more work. See `SKILL.md` for the binding rule.

## Development

```sh
uv run tests/test_remote_windows.py
uv run tests/test_bootstrap_remote_windows.py
```

The tests exercise the adapter against an in-process mock MCP server and the
bootstrap helper against a fake AweSun CLI. They do not replace a live Windows
validation; see [references/field-notes.md](references/field-notes.md) for the
current live-test history. These Python tests are not wired into `just check`;
run them explicitly when changing the skill.

## Upstream

See `UPSTREAM.md` for the upstream commit and modification record. The
project-owned files are `SKILL.md`, `README.md`, `UPSTREAM.md`,
`references/remote-windows-guide.md`, `references/windows-mcp.md`,
`references/field-notes.md`, `windows/*`, and the helper, adapter and test
scripts.
