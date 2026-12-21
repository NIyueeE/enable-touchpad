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

   Connect to a bound device with `--remote-id` and its host access password.
   With `awesun-cli` 1.0.9, `--fastcode` permits only `desktop` and `file`;
   the `cmd` and `forward` sessions needed here require the bound-device path.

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
   the dynamically assigned local port:

   ```sh
   awesun-cli forward config <forward_session_id> \
     --channels '[{"channel_id":"windows-mcp","address":"localhost","port":8000}]'
   ```

   Use `localhost` as the remote target address. In the first live test,
   forwarding `127.0.0.1:8000` failed while `localhost:8000` worked, even though
   Windows-MCP itself was bound to `127.0.0.1:8000`.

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

## Field-verified pitfalls

- **Stale AweSun cache:** an online device can show offline until
  `awesun-cli config clean-cache` is run and the device list is queried again.
- **Fastcode is not enough:** `--fastcode` cannot open `cmd` or `forward` in
  CLI 1.0.9; use a bound device and host access password.
- **Forward address:** use `localhost` for the Windows-MCP port forward target
  as above; `127.0.0.1` failed in the first live test.
- **Pin the engine:** bare `uvx windows-mcp serve` can pick Python 3.13 and
  Windows-MCP 0.8.5; that lacks `ControlStatus` and fails the adapter's
  required-tool check. Even after uv's default became 3.14 and bare uvx
  resolved 0.9.1, the instance remained diagnostic (no auth, exclusions or
  persistent task). Use the bootstrap or
  `uvx --python 3.14 --from windows-mcp==0.9.1 ...`.
- **`session exec` and file transfer:** avoid large or long-running direct
  command output; write diagnostics to files and retrieve them with a `file`
  session. Poll a file transfer to `finished` before using it; uploading a local
  directory places it as a named subdirectory under the remote path.

## Local tests

```sh
uv run .agents/skills/use-remote-windows/tests/test_remote_windows.py
```

The integration tests start a local MCP server in the test process and exercise
authentication, tool listing and a `Snapshot` call. They do not replace a live
Windows validation. A manual Windows-MCP 0.9.1 instance on Python 3.14 has
passed the adapter's `doctor` (`ready: true`), returned `ControlStatus` and a
read-only `Snapshot` through AweSun. The bootstrap Check has run live and
correctly reported `ready: false` for that manual profile because its config,
auth and ONLOGON task were absent; the `-Mode Install` path is still untested.

## Upstream

See `UPSTREAM.md` for the upstream commit and modification record. The
project-owned files are `SKILL.md`, `README.md`, `UPSTREAM.md`,
`references/remote-windows-guide.md`, `references/windows-mcp.md`,
`windows/*` and the remote adapter/test scripts.
