#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
"""Offline tests for the Linux-side AweSun bootstrap helper.

Run with:
    uv run .agents/skills/use-remote-windows/tests/test_bootstrap_remote_windows.py

A fake `awesun-cli` executable simulates the controller commands so the
helper's parsing, state reuse, session orchestration, token redaction and
install approval gate can be exercised without a Windows machine.
"""

from __future__ import annotations

import contextlib
import io
import json
import os
import stat
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import bootstrap_remote_windows as helper

FAKE_CLI = r"""#!/usr/bin/env python3
import json
import os
import re
import sys
from pathlib import Path

db_path = Path(os.environ["FAKE_AWESUN_DB"])
db = json.loads(db_path.read_text()) if db_path.is_file() else {
    "sessions": {},
    "next_session": 1,
    "transfers": [],
    "next_transfer": 1,
    "connect_calls": 0,
    "cache_cleared": False,
}
try:
    sys.stdin.read()
except OSError:
    pass

def save():
    db_path.write_text(json.dumps(db))

def out(value):
    print(json.dumps(value, ensure_ascii=False))

argv = sys.argv[1:]
if argv == ["--version"]:
    print("version: fake-1.0.9")
    sys.exit(0)
if argv[:2] == ["login", "status"]:
    print("Logged in as fake-account")
    sys.exit(0)
if argv[:2] == ["config", "clean-cache"]:
    db["cache_cleared"] = True
    save()
    out({"success": True})
    sys.exit(0)
if argv[:2] == ["device", "ls"]:
    online = True
    if os.environ.get("FAKE_OFFLINE_FIRST") == "1":
        online = bool(db.get("cache_cleared"))
    out([{"remote_id": "123456789", "name": "FAKE-PC", "online": online}])
    sys.exit(0)
if argv[:2] == ["session", "ls"]:
    types = {"cmd": "cmd2", "file": "file", "forward": "forward"}
    rows = []
    for kind, sid in db["sessions"].items():
        rows.append({"session_id": str(sid), "type": types[kind], "status": "connected"})
    out(rows)
    sys.exit(0)
if argv[:2] == ["session", "connect"]:
    db["connect_calls"] += 1
    kind = argv[argv.index("--type") + 1]
    if kind not in db["sessions"]:
        db["sessions"][kind] = db["next_session"]
        db["next_session"] += 1
    save()
    out({"session_id": str(db["sessions"][kind]), "status": "connected"})
    sys.exit(0)
if argv[:2] == ["session", "exec"]:
    sid = argv[2]
    cmd = " ".join(argv[argv.index("/c") + 1 :])
    if "hostname" in cmd:
        begin = re.search(r"__DSH_BEGIN_[0-9a-f]+__", cmd)
        end = re.search(r"__DSH_END_[0-9a-f]+__", cmd)
        print(begin.group(0))
        print("fake-host")
        print(end.group(0))
        sys.exit(0)
    if "%TEMP%" in cmd:
        begin = re.search(r"__DSH_BEGIN_[0-9a-f]+__", cmd)
        end = re.search(r"__DSH_END_[0-9a-f]+__", cmd)
        print(begin.group(0))
        print(r"C:\FakeTemp")
        print(end.group(0))
        sys.exit(0)
    if "bootstrap.ps1" in cmd and "-Mode Check" in cmd:
        sys.exit(0)
    print("", end="")
    sys.exit(0)
if argv[:2] == ["file", "mkdir"]:
    out({"success": True, "message": "created"})
    sys.exit(0)
if argv[:2] == ["file", "transfer"]:
    if argv[2] == "status":
        out(db["transfers"])
        sys.exit(0)
    direction = argv[argv.index("--type") + 1]
    local = argv[argv.index("--local") + 1]
    remote = argv[argv.index("--remote") + 1]
    tid = str(db["next_transfer"])
    db["next_transfer"] += 1
    if direction == "down":
        name = remote.replace("\\", "/").rsplit("/", 1)[-1]
        local_dir = Path(local)
        local_dir.mkdir(parents=True, exist_ok=True)
        if name == "bootstrap-check.json":
            ready = os.environ.get("FAKE_CHECK_READY", "1") == "1"
            check = {
                "ready": ready,
                "mode": "Check",
                "session_id": int(os.environ.get("FAKE_CHECK_SESSION", "1")),
                "user_interactive": os.environ.get("FAKE_USER_INTERACTIVE", "1") == "1",
                "windows_mcp_installed_version": os.environ.get("FAKE_INSTALLED_VERSION", "0.9.1"),
                "windows_mcp_version_matches": True,
                "config_path": r"C:\Users\FakeUser\.windows-mcp\config.toml",
                "config_exists": os.environ.get("FAKE_CONFIG_EXISTS", "1") == "1",
                "auth_key_configured": os.environ.get("FAKE_AUTH_CONFIGURED", "1") == "1",
                "scheduled_task_installed": os.environ.get("FAKE_TASK_INSTALLED", "1") == "1",
                "server_listening": os.environ.get("FAKE_SERVER_LISTENING", "1") == "1",
            }
            (local_dir / name).write_text(json.dumps(check))
        elif name == "config.toml":
            (local_dir / name).write_text(
                '[server]\ntransport = "streamable-http"\nport = 8000\n'
                'auth_key = "fake-auth-secret"\n'
            )
        else:
            (local_dir / name).write_text(f"fake file {name}")
    db["transfers"].append(
        {
            "transfer_id": tid,
            "type": direction,
            "local_path": local,
            "remote_path": remote,
            "state": "finished",
        }
    )
    save()
    out({"success": True, "transfer_id": tid})
    sys.exit(0)
if argv[:1] == ["file"] and len(argv) >= 2 and argv[1] == "ls":
    out([])
    sys.exit(0)
if argv[:2] == ["forward", "config"]:
    channel = json.loads(argv[argv.index("--channels") + 1])[0]
    if os.environ.get("FAKE_REJECT_FORWARD") == "1" or (
        os.environ.get("FAKE_REJECT_LOCALHOST") == "1"
        and channel["address"] == "localhost"
    ):
        print("Error: failed to set forward config: fake rejection", file=sys.stderr)
        sys.exit(2)
    out([
        {
            "id": 1,
            "channel_id": channel["channel_id"],
            "address": channel["address"],
            "port": channel["port"],
            "local_address": "127.0.0.1",
            "local_port": 42424,
        }
    ])
    sys.exit(0)
print(f"fake awesun-cli: unsupported args {argv}", file=sys.stderr)
sys.exit(2)
"""


class BootstrapHelperTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory(prefix="etp-bootstrap-test-")
        self.root = Path(self.temp.name)
        self.bin_dir = self.root / "bin"
        self.bin_dir.mkdir()
        self.fake_cli = self.bin_dir / "awesun-cli"
        self.fake_cli.write_text(FAKE_CLI, encoding="utf-8")
        self.fake_cli.chmod(0o755)
        self.db_path = self.root / "awesun-db.json"
        self.config_root = self.root / "config"
        self.state_path = self.config_root / "state.json"
        self.host_file = self.root / "host-access.key"
        self.host_file.write_text("host-access-secret-xyz\n", encoding="utf-8")
        self.host_file.chmod(0o600)
        self.env = {
            "PATH": str(self.bin_dir) + os.pathsep + os.environ["PATH"],
            "FAKE_AWESUN_DB": str(self.db_path),
            "XDG_CONFIG_HOME": str(self.config_root),
        }
        self.env_patch = patch.dict(os.environ, self.env)
        self.env_patch.start()
        self.addCleanup(self.env_patch.stop)
        self.original_listener_ports = helper._awesun_listener_ports
        self.listener_patch = patch.object(
            helper, "_awesun_listener_ports", return_value=[]
        )
        self.listener_patch.start()
        self.addCleanup(self.listener_patch.stop)
        self.probe_patch = patch.object(helper, "_probe_windows_mcp", return_value=True)
        self.probe_patch.start()
        self.addCleanup(self.probe_patch.stop)

    def tearDown(self) -> None:
        self.temp.cleanup()

    def run_cli(self, argv: list[str]) -> tuple[int, dict]:
        stdout = io.StringIO()
        with contextlib.redirect_stdout(stdout):
            code = helper.main(argv)
        return code, json.loads(stdout.getvalue())

    def common_args(self) -> list[str]:
        return [
            "--remote-id",
            "123456789",
            "--state-file",
            str(self.state_path),
            "--host-access-file",
            str(self.host_file),
        ]

    def test_preflight_and_cached_offline_refresh(self) -> None:
        with patch.dict(os.environ, {"FAKE_OFFLINE_FIRST": "1"}):
            code, payload = self.run_cli(
                [
                    "preflight",
                    "--remote-id",
                    "123456789",
                    "--state-file",
                    str(self.state_path),
                    "--host-access-file",
                    str(self.host_file),
                ]
            )
        self.assertEqual(code, 0, payload)
        self.assertTrue(payload["ok"])
        self.assertTrue(payload["device"]["cache_refreshed"])
        self.assertEqual(payload["device"]["name"], "FAKE-PC")
        self.assertEqual(payload["credential"]["source"], "file")
        self.assertEqual(payload["next_action"], "prepare")
        self.assertNotIn("host-access-secret-xyz", json.dumps(payload))
        self.assertFalse(self.state_path.exists())

    def test_prepare_builds_private_state_and_downloads_auth_config(self) -> None:
        code, payload = self.run_cli(["prepare", *self.common_args()])
        self.assertEqual(code, 0, payload)
        self.assertTrue(payload["ok"])
        self.assertTrue(payload["check_ready"])
        self.assertTrue(payload["forward_ready"])
        self.assertEqual(payload["next_action"], "run_doctor")
        self.assertEqual(payload["state_file"], str(self.state_path))
        self.assertEqual(payload["forward"]["local_port"], 42424)
        self.assertTrue(payload["mcp_url"].endswith(":42424/mcp/"))
        self.assertEqual(payload["target"]["hostname"], "fake-host")

        state = json.loads(self.state_path.read_text())
        self.assertEqual(state["sessions"], {"cmd": "1", "file": "2", "forward": "3"})
        self.assertEqual(state["mcp_url"], "http://127.0.0.1:42424/mcp/")
        auth_path = Path(state["auth_key_config"])
        self.assertTrue(auth_path.is_file())
        self.assertEqual(auth_path.name, "windows-mcp-123456789.toml")
        self.assertEqual(stat.S_IMODE(self.state_path.stat().st_mode), 0o600)
        self.assertEqual(stat.S_IMODE(auth_path.stat().st_mode), 0o600)
        rendered = json.dumps(payload) + self.state_path.read_text()
        for secret in ("host-access-secret-xyz", "fake-auth-secret"):
            self.assertNotIn(secret, rendered)

        original_connects = json.loads(self.db_path.read_text())["connect_calls"]
        code, second = self.run_cli(["prepare", *self.common_args()])
        self.assertEqual(code, 0, second)
        state2 = json.loads(self.state_path.read_text())
        self.assertEqual(state2["sessions"], state["sessions"])
        self.assertEqual(
            json.loads(self.db_path.read_text())["connect_calls"], original_connects
        )

    def test_manual_server_requires_stop_before_install(self) -> None:
        with patch.dict(
            os.environ,
            {
                "FAKE_CHECK_READY": "0",
                "FAKE_SERVER_LISTENING": "1",
                "FAKE_TASK_INSTALLED": "0",
                "FAKE_CONFIG_EXISTS": "0",
                "FAKE_AUTH_CONFIGURED": "0",
                "FAKE_INSTALLED_VERSION": "",
            },
        ):
            code, prepared = self.run_cli(["prepare", *self.common_args()])
            self.assertEqual(code, 0, prepared)
            self.assertTrue(prepared["ok"])
            self.assertFalse(prepared["check_ready"])
            self.assertEqual(prepared["next_action"], "stop_manual_server")
            code, installed = self.run_cli(
                ["install", "--user-approved-install", *self.common_args()]
            )
        self.assertEqual(code, 1)
        self.assertFalse(installed["ok"])
        self.assertEqual(installed["next_action"], "stop_manual_server")
        state = json.loads(self.state_path.read_text())
        self.assertNotIn("last_install", state)

    def test_install_requires_explicit_approval_before_remote_work(self) -> None:
        code, payload = self.run_cli(["install", *self.common_args()])
        self.assertEqual(code, 1)
        self.assertFalse(payload["ok"])
        self.assertIn("approval", payload["error"])
        self.assertEqual(payload["next_action"], "get_install_approval")
        self.assertFalse(self.state_path.exists())
        self.assertFalse(self.db_path.exists())

    def test_forward_address_falls_back_when_localhost_is_stale(self) -> None:
        with patch.dict(os.environ, {"FAKE_REJECT_LOCALHOST": "1"}):
            code, payload = self.run_cli(["prepare", *self.common_args()])
        self.assertEqual(code, 0, payload)
        self.assertTrue(payload["forward_ready"])
        self.assertEqual(payload["forward"]["address"], "localhost.")
        self.assertEqual(payload["forward"]["local_port"], 42424)

    def test_prepare_reuses_restored_forward_listener(self) -> None:
        with (
            patch.dict(os.environ, {"FAKE_REJECT_FORWARD": "1"}),
            patch.object(helper, "_awesun_listener_ports", return_value=[42424]),
            patch.object(helper, "_probe_windows_mcp", return_value=True) as probe,
        ):
            code, payload = self.run_cli(["prepare", *self.common_args()])
        self.assertEqual(code, 0, payload)
        self.assertTrue(payload["forward_ready"])
        self.assertEqual(payload["forward"]["source"], "restored")
        self.assertEqual(payload["forward"]["local_port"], 42424)
        self.assertEqual(payload["mcp_url"], "http://127.0.0.1:42424/mcp/")
        probe.assert_any_call(42424, "fake-auth-secret")

    def test_forward_failure_saves_config_and_next_action(self) -> None:
        with patch.dict(os.environ, {"FAKE_REJECT_FORWARD": "1"}):
            code, payload = self.run_cli(["prepare", *self.common_args()])
        self.assertEqual(code, 1)
        self.assertFalse(payload["ok"])
        self.assertEqual(payload["next_action"], "fix_forward")
        state = json.loads(self.state_path.read_text())
        self.assertEqual(state["next_action"], "fix_forward")
        self.assertTrue(state.get("auth_key_config"))
        self.assertTrue(Path(state["auth_key_config"]).is_file())
        self.assertNotIn("fake-auth-secret", self.state_path.read_text())

    def test_awesun_listener_parser_only_keeps_loopback_cli_listeners(self) -> None:
        sample = (
            "LISTEN 0 128 127.0.0.1:42424 0.0.0.0:* "
            'users:(("awesun-cli",pid=10,fd=1))\n'
            "LISTEN 0 128 127.0.0.1:42425 0.0.0.0:* "
            'users:(("python",pid=11,fd=2))\n'
            "LISTEN 0 128 0.0.0.0:42426 0.0.0.0:* "
            'users:(("awesun-cli",pid=10,fd=3))'
        )
        completed = subprocess.CompletedProcess([], 0, stdout=sample, stderr="")
        with patch.object(helper.subprocess, "run", return_value=completed):
            self.assertEqual(self.original_listener_ports(), [42424])

    def test_credential_file_mode_and_saved_grant(self) -> None:
        self.host_file.chmod(0o644)
        code, payload = self.run_cli(["preflight", *self.common_args()])
        self.assertEqual(code, 1)
        self.assertEqual(payload["next_action"], "provide_credentials")
        self.assertIn("chmod 600", payload["error"])

        self.host_file.unlink()
        args = [
            "preflight",
            "--remote-id",
            "123456789",
            "--state-file",
            str(self.state_path),
            "--use-saved-grant",
        ]
        code, payload = self.run_cli(args)
        self.assertEqual(code, 0, payload)
        self.assertEqual(payload["credential"]["source"], "saved_grant")

    def test_next_action_precedence(self) -> None:
        self.assertEqual(
            helper._next_action(
                {
                    "ready": False,
                    "user_interactive": True,
                    "session_id": 1,
                    "server_listening": True,
                    "scheduled_task_installed": False,
                },
                False,
            ),
            "stop_manual_server",
        )
        self.assertEqual(
            helper._next_action(
                {
                    "ready": False,
                    "user_interactive": True,
                    "session_id": 1,
                    "server_listening": False,
                    "scheduled_task_installed": False,
                },
                False,
            ),
            "install_required",
        )
        self.assertEqual(
            helper._next_action(
                {
                    "ready": True,
                    "user_interactive": True,
                    "session_id": 1,
                    "server_listening": True,
                    "scheduled_task_installed": True,
                },
                False,
            ),
            "fix_forward",
        )
        self.assertEqual(
            helper._next_action(
                {
                    "ready": True,
                    "user_interactive": True,
                    "session_id": 1,
                    "server_listening": True,
                    "scheduled_task_installed": True,
                },
                True,
            ),
            "run_doctor",
        )
        self.assertEqual(
            helper._next_action(
                {"ready": True, "user_interactive": False, "session_id": 0},
                True,
            ),
            "fix_interactive_session",
        )

    def test_exec_session_retries_transient_status_failure(self) -> None:
        failed = subprocess.CompletedProcess(
            [],
            0,
            stdout='STATUS  MESSAGE\nFAIL    exec "fake" failed\n',
            stderr="",
        )
        succeeded = subprocess.CompletedProcess(
            [],
            0,
            stdout="STATUS  MESSAGE\nOK\nhostname output\n",
            stderr="",
        )
        with (
            patch.object(helper, "_run_awesun", side_effect=[failed, succeeded]) as run,
            patch.object(helper.time, "sleep"),
        ):
            output = helper._exec_session("1", "hostname")
        self.assertIn("hostname output", output)
        self.assertEqual(run.call_count, 2)

    def test_install_worker_script_quotes_paths_and_carries_flags(self) -> None:
        script = helper._install_script_text(
            r"C:\Users\O'Brien\Temp\bootstrap.ps1",
            r"C:\Users\O'Brien\Temp\out.json",
            r"C:\Users\O'Brien\Temp\err.txt",
            r"C:\Users\O'Brien\Temp\exit.txt",
            unattended=True,
            keep_telemetry=True,
        )
        self.assertIn("O''Brien", script)
        self.assertIn("-Mode', 'Install'", script)
        self.assertIn("+= '-Unattended'", script)
        self.assertIn("+= '-KeepTelemetry'", script)
        self.assertIn("Start-Process", script)


if __name__ == "__main__":
    unittest.main()
