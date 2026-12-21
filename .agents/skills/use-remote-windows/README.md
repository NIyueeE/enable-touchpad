# use-remote-windows

Project-local Agent Skill for controlling a remote Windows machine through
AweSun (`awesun-cli`). It is a private fork of
[`OrayDev/awesun-cli-skill`](https://github.com/OrayDev/awesun-cli-skill)
v1.0.6 (MIT). The upstream command references and coordinate helper are kept.

DSH loads it from this repository's `.agents/skills/use-remote-windows/`
directory; no global profile change is needed.

## Dependency contract

The full Computer Use profile treats these as Windows-side hard dependencies:

- AweSun Windows GUI client (transport endpoint)
- Windows-MCP 0.9.1 (UIA/action engine), pinned in
  `windows/requirements.json`
- Python 3.14+, installed and managed by `uv` during bootstrap
- an unlocked interactive Windows desktop (not a service or session 0)

WebView2 Runtime is required for the `enable-touchpad` Tauri test build.
Neither the AweSun official `awesun-mcp-server.exe` nor a custom PowerShell
UIA helper is required. File-transfer-only or command-only work can still use
`awesun-cli` without Windows-MCP; the UIA-driven workflow refuses to run
without it.

## Contents

| Path | Purpose |
|------|---------|
| `SKILL.md` | Entry point: dependency contract, first connection, loop, rules |
| `references/remote-windows-guide.md` | Target preparation and connection procedure |
| `references/windows-mcp.md` | Engine pin, bootstrap, auth, tool policy, failures |
| `windows/requirements.json` | Pinned Windows-MCP version, Python version, tools and transport |
| `windows/bootstrap.ps1` | Windows `-Mode Check` / approved `-Mode Install` bootstrap |
| `scripts/remote_windows.py` | Local MCP adapter (`doctor`, `tools`, `call`) |
| `scripts/coordinates.py` | Upstream pixel-to-normalized coordinate helper |
| `tests/test_remote_windows.py` | Offline adapter tests and mock-MCP integration tests |
| `references/*-guide.md` | Upstream `awesun-cli` scenario references |
| `UPSTREAM.md` | Upstream repository, base commit and fork changes |
| `LICENSE` | Upstream MIT license and copyright notice |

## Quick start

Run the `uv run` commands below from the repository root.

1. Verify the Linux-side controller and target access:

   ```sh
   awesun-cli login status
   awesun-cli session ls
   ```

2. Upload `windows/requirements.json` and `windows/bootstrap.ps1` to Windows.
   From an AweSun `cmd` session:

   ```powershell
   powershell.exe -NoProfile -ExecutionPolicy Bypass -File C:\path\to\windows\bootstrap.ps1 -Mode Check
   ```

3. After explicit approval, provision the pinned engine with `-Mode Install`.
   It installs `uv`/Python if needed, installs
   `windows-mcp==0.9.1`, writes the canonical config, registers the
   Windows-MCP ONLOGON task and starts it.

4. Forward Windows loopback port 8000 with an AweSun `forward` session and note
   the dynamically assigned local port.

5. Copy `server.auth_key` from Windows-MCP's config into a private local file.
   The adapter accepts the config directly via `--auth-key-config`.

6. Run the doctor:

   ```sh
   export WINDOWS_MCP_URL='http://127.0.0.1:<local_port>/mcp/'
   export WINDOWS_MCP_AUTH_KEY_CONFIG="$HOME/.config/use-remote-windows/windows-mcp.toml"
   uv run .agents/skills/use-remote-windows/scripts/remote_windows.py doctor
   ```

7. Call `Snapshot` before using any visual fallback:

   ```sh
   uv run .agents/skills/use-remote-windows/scripts/remote_windows.py call Snapshot --args '{"use_vision": false}'
   ```

The adapter's PEP 723 metadata pins the local MCP client SDK (`mcp==2.4.0`);
`uv run` resolves it without changing the system Python environment.

## Local tests

```sh
uv run .agents/skills/use-remote-windows/tests/test_remote_windows.py
```

The integration tests start a local MCP server in the test process and exercise
authentication, tool listing and a `Snapshot` call. They do not replace a live
Windows validation. The Windows bootstrap has been parser-checked; the first
real Windows connection should run both `-Mode Check` and the adapter
`doctor` before any action.

## Upstream

See `UPSTREAM.md` for the upstream commit and modification record. The
project-owned files are `SKILL.md`, `README.md`, `UPSTREAM.md`,
`references/remote-windows-guide.md`, `references/windows-mcp.md`,
`windows/*` and the remote adapter/test scripts.
