#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# dependencies = [
#   "mcp==2.4.0",
# ]
# ///
"""Offline tests for the local Windows-MCP adapter.

Run with:
    uv run .agents/skills/use-remote-windows/tests/test_remote_windows.py

The integration tests start a local MCP server with the required tool names so
that the adapter's MCP handshake, auth header, tool listing and result boundary
are exercised without a Windows machine.
"""

from __future__ import annotations

import argparse
import asyncio
import base64
import contextlib
import io
import json
import logging
import os
import socket
import sys
import tempfile
import threading
import time
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import uvicorn
from mcp import types
from mcp.server.mcpserver import MCPServer
from starlette.responses import JSONResponse

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "scripts"))
import remote_windows as adapter

REQUIREMENTS = adapter.load_requirements()
WINDOWS_MCP = REQUIREMENTS["windows_mcp"]
REQUIRED_TOOLS = list(WINDOWS_MCP["required_tools"])
TEST_AUTH_KEY = "test-auth-key"


class BearerMiddleware:
    """Require a bearer token for the local MCP test server."""

    def __init__(self, app, token: str) -> None:
        self.app = app
        self.token = token

    async def __call__(self, scope, receive, send) -> None:
        if scope["type"] == "http":
            headers = {key.lower(): value for key, value in scope.get("headers", [])}
            if headers.get(b"authorization") != f"Bearer {self.token}".encode():
                response = JSONResponse(
                    {"error": "missing bearer token"}, status_code=401
                )
                await response(scope, receive, send)
                return
        await self.app(scope, receive, send)


def _free_port() -> int:
    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    sock.bind(("127.0.0.1", 0))
    port = sock.getsockname()[1]
    sock.close()
    return port


class AdapterUnitTests(unittest.TestCase):
    def test_normalize_endpoint_adds_default_path(self) -> None:
        self.assertEqual(
            adapter.normalize_endpoint("http://127.0.0.1:8765"),
            "http://127.0.0.1:8765/mcp/",
        )
        self.assertEqual(
            adapter.normalize_endpoint("http://localhost:8765/custom"),
            "http://localhost:8765/custom",
        )

    def test_normalize_endpoint_rejects_non_loopback_by_default(self) -> None:
        with self.assertRaises(adapter.AdapterError):
            adapter.normalize_endpoint("http://example.com/mcp/")
        self.assertEqual(
            adapter.normalize_endpoint(
                "http://example.com/mcp/", allow_non_loopback=True
            ),
            "http://example.com/mcp/",
        )

    def test_normalize_endpoint_rejects_invalid_or_credential_urls(self) -> None:
        for value in (
            "ftp://127.0.0.1/mcp/",
            "http://user:pass@127.0.0.1/mcp/",
            "not-a-url",
        ):
            with self.subTest(value=value), self.assertRaises(adapter.AdapterError):
                adapter.normalize_endpoint(value)

    def test_auth_file_takes_precedence(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            key_path = Path(temp_dir) / "auth.key"
            key_path.write_text("file-secret\n", encoding="utf-8")
            args = argparse.Namespace(
                auth_key_file=str(key_path), allow_non_loopback=False
            )
            with patch.dict(
                os.environ,
                {adapter.AUTH_ENV: "env-secret", adapter.AUTH_FILE_ENV: ""},
                clear=False,
            ):
                self.assertEqual(adapter.resolve_auth(args), ("file-secret", "file"))

    def test_auth_env_fallback(self) -> None:
        args = argparse.Namespace(auth_key_file=None, allow_non_loopback=False)
        with patch.dict(
            os.environ,
            {adapter.AUTH_ENV: "env-secret", adapter.AUTH_FILE_ENV: ""},
            clear=False,
        ):
            self.assertEqual(adapter.resolve_auth(args), ("env-secret", "env"))

    def test_auth_config_extracts_server_key(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            config_path = Path(temp_dir) / "config.toml"
            config_path.write_text(
                '[server]\nauth_key = "config-secret"\n',
                encoding="utf-8",
            )
            args = argparse.Namespace(
                auth_key_file=None,
                auth_key_config=str(config_path),
                allow_non_loopback=False,
            )
            with patch.dict(
                os.environ,
                {
                    adapter.AUTH_ENV: "env-secret",
                    adapter.AUTH_FILE_ENV: "",
                    adapter.AUTH_CONFIG_ENV: "",
                },
                clear=False,
            ):
                self.assertEqual(
                    adapter.resolve_auth(args), ("config-secret", "config")
                )

    def test_state_file_supplies_endpoint_and_auth(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            state_path = Path(temp_dir) / "state.json"
            config_path = Path(temp_dir) / "windows-mcp.toml"
            config_path.write_text(
                '[server]\nauth_key = "state-secret"\n', encoding="utf-8"
            )
            state_path.write_text(
                json.dumps(
                    {
                        "mcp_url": "http://127.0.0.1:43210/mcp/",
                        "auth_key_config": str(config_path),
                    }
                ),
                encoding="utf-8",
            )
            args = argparse.Namespace(
                state_file=str(state_path),
                url=None,
                auth_key_file=None,
                auth_key_config=None,
                allow_non_loopback=False,
            )
            with patch.dict(
                os.environ,
                {
                    adapter.URL_ENV: "",
                    adapter.AUTH_ENV: "",
                    adapter.AUTH_FILE_ENV: "",
                    adapter.AUTH_CONFIG_ENV: "",
                    adapter.STATE_ENV: "",
                },
                clear=False,
            ):
                self.assertEqual(
                    adapter.resolve_endpoint(args),
                    "http://127.0.0.1:43210/mcp/",
                )
                self.assertEqual(adapter.resolve_auth(args), ("state-secret", "config"))

    def test_explicit_endpoint_does_not_mix_in_state_auth(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            state_path = Path(temp_dir) / "state.json"
            config_path = Path(temp_dir) / "windows-mcp.toml"
            config_path.write_text(
                '[server]\nauth_key = "state-secret"\n', encoding="utf-8"
            )
            state_path.write_text(
                json.dumps({"auth_key_config": str(config_path)}), encoding="utf-8"
            )
            args = argparse.Namespace(
                state_file=str(state_path),
                url="http://127.0.0.1:43210/mcp/",
                auth_key_file=None,
                auth_key_config=None,
                allow_non_loopback=False,
            )
            with patch.dict(
                os.environ,
                {
                    adapter.AUTH_ENV: "",
                    adapter.AUTH_FILE_ENV: "",
                    adapter.AUTH_CONFIG_ENV: "",
                },
                clear=False,
            ):
                self.assertEqual(adapter.resolve_auth(args), (None, "none"))

    def test_missing_explicit_state_file_is_an_error(self) -> None:
        args = argparse.Namespace(
            state_file="/definitely/not/a/state.json",
            url=None,
            auth_key_file=None,
            auth_key_config=None,
            allow_non_loopback=False,
        )
        with self.assertRaises(adapter.AdapterError):
            adapter.resolve_endpoint(args)

    def test_parse_arguments_requires_object(self) -> None:
        self.assertEqual(adapter._parse_arguments('{"a": 1}'), {"a": 1})
        for value in ("[]", "not-json"):
            with self.subTest(value=value), self.assertRaises(adapter.AdapterError):
                adapter._parse_arguments(value)

    def test_check_awesun_hides_account_identity(self) -> None:
        login = SimpleNamespace(
            returncode=0, stdout="Logged in as private-account\n", stderr=""
        )
        sessions = SimpleNamespace(
            returncode=0,
            stdout=json.dumps(
                [{"session_id": "1", "type": "desktop", "status": "connected"}]
            ),
            stderr="",
        )
        with (
            patch.object(
                adapter.shutil, "which", return_value="/usr/local/bin/awesun-cli"
            ),
            patch.object(adapter.subprocess, "run", side_effect=[login, sessions]),
        ):
            status = adapter.check_awesun()
        rendered = json.dumps(status)
        self.assertTrue(status["ok"])
        self.assertNotIn("private-account", rendered)
        self.assertEqual(status["sessions"][0]["type"], "desktop")

    def test_tool_result_saves_images_and_keeps_structured_content(self) -> None:
        image_bytes = b"\x89PNG\r\n\x1a\nfake"
        result = types.CallToolResult(
            content=[
                types.TextContent(type="text", text="desktop state"),
                types.ImageContent(
                    type="image",
                    data=base64.b64encode(image_bytes).decode("ascii"),
                    mime_type="image/png",
                ),
            ],
            structured_content={"window": "enable-touchpad"},
            is_error=False,
        )
        with tempfile.TemporaryDirectory() as temp_dir:
            payload = adapter.tool_result_payload(result, image_dir=Path(temp_dir))
            image = payload["content"][1]
            saved = Path(image["path"])
            self.assertTrue(saved.is_file())
            self.assertEqual(saved.read_bytes(), image_bytes)
            self.assertEqual(image["mimeType"], "image/png")
            self.assertEqual(
                payload["structuredContent"], {"window": "enable-touchpad"}
            )
            self.assertFalse(payload["isError"])


class AdapterIntegrationTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        logging.getLogger("mcp").setLevel(logging.WARNING)
        logging.getLogger("httpx").setLevel(logging.WARNING)
        logging.getLogger("httpx2").setLevel(logging.WARNING)
        logging.getLogger("uvicorn").setLevel(logging.ERROR)
        cls.server = MCPServer("windows-mcp", version="4.2.10")

        @cls.server.tool(name="Snapshot")
        def snapshot(use_vision: bool = False) -> str:
            return f"snapshot use_vision={use_vision}"

        for name in REQUIRED_TOOLS:
            if name == "Snapshot":
                continue

            def make_tool(tool_name: str):
                def tool() -> str:
                    return f"{tool_name} ok"

                tool.__name__ = tool_name.lower()
                return tool

            cls.server.tool(name=name)(make_tool(name))

        app = cls.server.streamable_http_app(streamable_http_path="/mcp/")
        app = BearerMiddleware(app, TEST_AUTH_KEY)
        cls.port = _free_port()
        cls.uvicorn = uvicorn.Server(
            uvicorn.Config(app, host="127.0.0.1", port=cls.port, log_level="error")
        )
        cls.thread = threading.Thread(target=cls.uvicorn.run, daemon=True)
        cls.thread.start()
        for _ in range(200):
            if cls.uvicorn.started:
                break
            time.sleep(0.05)
        if not cls.uvicorn.started:
            raise RuntimeError("test MCP server did not start")
        cls.endpoint = f"http://127.0.0.1:{cls.port}/mcp/"
        cls.temp_dir = tempfile.TemporaryDirectory()
        cls.key_path = Path(cls.temp_dir.name) / "auth.key"
        cls.key_path.write_text(TEST_AUTH_KEY, encoding="utf-8")
        cls.config_path = Path(cls.temp_dir.name) / "config.toml"
        cls.config_path.write_text(
            f'[server]\nauth_key = "{TEST_AUTH_KEY}"\n',
            encoding="utf-8",
        )

    @classmethod
    def tearDownClass(cls) -> None:
        cls.uvicorn.should_exit = True
        cls.thread.join(timeout=5)
        cls.temp_dir.cleanup()

    def _args(self, *, auth_file: str | None = None) -> argparse.Namespace:
        return argparse.Namespace(
            url=self.endpoint,
            auth_key_file=str(self.key_path) if auth_file is None else auth_file,
            allow_non_loopback=False,
        )

    def test_doctor_is_ready_with_matching_server_tools(self) -> None:
        payload = adapter.doctor_payload(
            self._args(),
            awesun_status=lambda: {
                "ok": True,
                "cli": "/usr/local/bin/awesun-cli",
                "logged_in": True,
                "sessions": [],
                "error": None,
            },
        )
        rendered = json.dumps(payload)
        self.assertTrue(payload["ready"], rendered)
        self.assertTrue(payload["windows_mcp"]["connected"])
        self.assertEqual(payload["windows_mcp"]["missing_tools"], [])
        self.assertNotIn(TEST_AUTH_KEY, rendered)

    def test_cli_doctor_prints_ready_json(self) -> None:
        fake_awesun = {
            "ok": True,
            "cli": "/usr/local/bin/awesun-cli",
            "logged_in": True,
            "sessions": [],
            "error": None,
        }
        stdout = io.StringIO()
        with (
            patch.object(adapter, "check_awesun", return_value=fake_awesun),
            contextlib.redirect_stdout(stdout),
        ):
            exit_code = adapter.main(
                [
                    "doctor",
                    "--url",
                    self.endpoint,
                    "--auth-key-config",
                    str(self.config_path),
                ]
            )
        payload = json.loads(stdout.getvalue())
        self.assertEqual(exit_code, 0)
        self.assertTrue(payload["ready"])
        self.assertTrue(payload["windows_mcp"]["connected"])

    def test_cli_doctor_uses_state_file(self) -> None:
        fake_awesun = {
            "ok": True,
            "cli": "/usr/local/bin/awesun-cli",
            "logged_in": True,
            "sessions": [],
            "error": None,
        }
        with tempfile.TemporaryDirectory() as temp_dir:
            state_path = Path(temp_dir) / "state.json"
            state_path.write_text(
                json.dumps(
                    {
                        "mcp_url": self.endpoint,
                        "auth_key_config": str(self.config_path),
                    }
                ),
                encoding="utf-8",
            )
            stdout = io.StringIO()
            with (
                patch.object(adapter, "check_awesun", return_value=fake_awesun),
                patch.dict(
                    os.environ,
                    {
                        adapter.URL_ENV: "",
                        adapter.AUTH_ENV: "",
                        adapter.AUTH_FILE_ENV: "",
                        adapter.AUTH_CONFIG_ENV: "",
                        adapter.STATE_ENV: "",
                    },
                    clear=False,
                ),
                contextlib.redirect_stdout(stdout),
            ):
                exit_code = adapter.main(["doctor", "--state-file", str(state_path)])
        payload = json.loads(stdout.getvalue())
        self.assertEqual(exit_code, 0)
        self.assertTrue(payload["ready"])
        self.assertTrue(payload["windows_mcp"]["connected"])
        self.assertNotIn(TEST_AUTH_KEY, stdout.getvalue())

    def test_tools_lists_windows_mcp_tools(self) -> None:
        payload = asyncio.run(adapter._tools_payload(self._args()))
        self.assertIn("Snapshot", payload["tools"])
        self.assertIn("ControlStatus", payload["tools"])
        self.assertEqual(payload["server"]["name"], "windows-mcp")

    def test_call_returns_tool_content(self) -> None:
        args = self._args()
        args.tool = "Snapshot"
        args.timeout = 30
        args.image_dir = None
        payload = asyncio.run(adapter._call_payload(args, {"use_vision": True}))
        self.assertTrue(payload["ok"])
        self.assertIn("snapshot use_vision=True", json.dumps(payload))

    def test_wrong_auth_key_fails(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            bad_key = Path(temp_dir) / "bad.key"
            bad_key.write_text("wrong-key", encoding="utf-8")
            payload = adapter.doctor_payload(
                self._args(auth_file=str(bad_key)),
                awesun_status=lambda: {
                    "ok": True,
                    "cli": "/usr/local/bin/awesun-cli",
                    "logged_in": True,
                    "sessions": [],
                    "error": None,
                },
            )
        self.assertFalse(payload["ready"])
        self.assertFalse(payload["windows_mcp"]["connected"])
        self.assertTrue(payload["windows_mcp"]["error"])


if __name__ == "__main__":
    unittest.main(verbosity=2)
