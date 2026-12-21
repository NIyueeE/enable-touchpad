#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# dependencies = [
#   "mcp==2.4.0",
# ]
# ///
"""Thin local adapter for the required Windows-MCP engine.

The AweSun CLI owns the connection and loopback forward. This adapter owns the
MCP session, the dependency check, and the tool-call result boundary. It never
stores credentials and only accepts loopback endpoints unless explicitly told
otherwise. It can read the bootstrap helper's non-secret state file for the
endpoint and the path to the private auth config.
"""

from __future__ import annotations

import argparse
import asyncio
import base64
import ipaddress
import json
import logging
import os
import shutil
import subprocess
import tempfile
import tomllib
from collections.abc import AsyncIterator, Callable
from contextlib import asynccontextmanager
from pathlib import Path
from typing import Any
from urllib.parse import urlsplit, urlunsplit

from mcp import ClientSession, types
from mcp.client.streamable_http import create_mcp_http_client, streamable_http_client

SKILL_ROOT = Path(__file__).resolve().parents[1]
REQUIREMENTS_PATH = SKILL_ROOT / "windows" / "requirements.json"
CLIENT_NAME = "use-remote-windows"
CLIENT_VERSION = "0.3.0"
AUTH_ENV = "WINDOWS_MCP_AUTH_KEY"
AUTH_FILE_ENV = "WINDOWS_MCP_AUTH_KEY_FILE"
AUTH_CONFIG_ENV = "WINDOWS_MCP_AUTH_KEY_CONFIG"
URL_ENV = "WINDOWS_MCP_URL"
STATE_ENV = "WINDOWS_MCP_STATE"


class AdapterError(RuntimeError):
    """A local or dependency error that should be reported to the caller."""


def load_requirements(path: Path = REQUIREMENTS_PATH) -> dict[str, Any]:
    """Read the pinned Windows-MCP dependency manifest."""
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise AdapterError(f"cannot read requirements manifest {path}: {exc}") from exc
    if not isinstance(data, dict) or not isinstance(data.get("windows_mcp"), dict):
        raise AdapterError(f"{path} does not contain a windows_mcp object")
    return data


def _is_loopback(hostname: str | None) -> bool:
    if hostname is None:
        return False
    if hostname.lower() in {"localhost", "127.0.0.1", "::1"}:
        return True
    try:
        return ipaddress.ip_address(hostname).is_loopback
    except ValueError:
        return False


def default_state_path() -> Path:
    override = os.environ.get("XDG_CONFIG_HOME")
    base = Path(override).expanduser() if override else Path.home() / ".config"
    return base / "use-remote-windows" / "state.json"


def _state_path(args: argparse.Namespace) -> Path | None:
    explicit = getattr(args, "state_file", None)
    if explicit:
        path = Path(explicit).expanduser()
        if not path.is_file():
            raise AdapterError(f"state file not found: {path}")
        return path
    from_env = os.environ.get(STATE_ENV)
    if from_env:
        path = Path(from_env).expanduser()
        if not path.is_file():
            raise AdapterError(f"state file not found: {path}")
        return path
    path = default_state_path()
    return path if path.is_file() else None


def _state(args: argparse.Namespace) -> dict[str, Any]:
    path = _state_path(args)
    if path is None:
        return {}
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise AdapterError(f"cannot read state file {path}: {exc}") from exc
    if not isinstance(data, dict):
        raise AdapterError(f"state file {path} is not a JSON object")
    return data


def normalize_endpoint(raw_url: str, *, allow_non_loopback: bool = False) -> str:
    """Validate an MCP URL and fill in the Windows-MCP default path."""
    parsed = urlsplit(raw_url)
    if parsed.scheme not in {"http", "https"}:
        raise AdapterError("MCP URL must use http:// or https://")
    if parsed.username is not None or parsed.password is not None:
        raise AdapterError(
            "MCP URL must not contain credentials; use an auth key file or env"
        )
    if not parsed.hostname:
        raise AdapterError("MCP URL must include a host")
    try:
        _ = parsed.port
    except ValueError as exc:
        raise AdapterError(f"invalid MCP URL port: {exc}") from exc
    if not allow_non_loopback and not _is_loopback(parsed.hostname):
        raise AdapterError(
            "refusing a non-loopback MCP endpoint; AweSun forward should expose it locally "
            "(pass --allow-non-loopback only when that exposure is intentional)"
        )
    path = parsed.path
    if not path or path == "/":
        path = "/mcp/"
    return urlunsplit((parsed.scheme, parsed.netloc, path, parsed.query, ""))


def resolve_endpoint(args: argparse.Namespace) -> str:
    raw_url = getattr(args, "url", None) or os.environ.get(URL_ENV)
    if not raw_url:
        raw_url = _state(args).get("mcp_url")
    if not raw_url:
        raise AdapterError(
            f"no MCP endpoint; pass --url, set {URL_ENV}, or create the bootstrap state file"
        )
    return normalize_endpoint(
        raw_url, allow_non_loopback=bool(getattr(args, "allow_non_loopback", False))
    )


def resolve_auth(args: argparse.Namespace) -> tuple[str | None, str]:
    """Return (key, source), keeping the key out of every printed result."""
    auth_file = getattr(args, "auth_key_file", None) or os.environ.get(AUTH_FILE_ENV)
    if auth_file:
        try:
            key = Path(auth_file).expanduser().read_text(encoding="utf-8").strip()
        except OSError as exc:
            raise AdapterError(f"cannot read auth key file: {exc}") from exc
        if not key:
            raise AdapterError(f"auth key file is empty: {auth_file}")
        return key, "file"
    auth_config = getattr(args, "auth_key_config", None) or os.environ.get(
        AUTH_CONFIG_ENV
    )
    if auth_config:
        try:
            config = tomllib.loads(
                Path(auth_config).expanduser().read_text(encoding="utf-8-sig")
            )
        except (OSError, tomllib.TOMLDecodeError) as exc:
            raise AdapterError(f"cannot read auth key config: {exc}") from exc
        server = config.get("server") if isinstance(config, dict) else None
        key = server.get("auth_key") if isinstance(server, dict) else None
        if not isinstance(key, str) or not key.strip():
            raise AdapterError("auth key config has no server.auth_key")
        return key.strip(), "config"
    key = os.environ.get(AUTH_ENV, "").strip()
    if key:
        return key, "env"
    if not (getattr(args, "url", None) or os.environ.get(URL_ENV)):
        state_config = _state(args).get("auth_key_config")
        if isinstance(state_config, str) and state_config.strip():
            try:
                config = tomllib.loads(
                    Path(state_config).expanduser().read_text(encoding="utf-8-sig")
                )
            except (OSError, tomllib.TOMLDecodeError) as exc:
                raise AdapterError(f"cannot read auth key config: {exc}") from exc
            server = config.get("server") if isinstance(config, dict) else None
            state_key = server.get("auth_key") if isinstance(server, dict) else None
            if not isinstance(state_key, str) or not state_key.strip():
                raise AdapterError("auth key config has no server.auth_key")
            return state_key.strip(), "config"
    return None, "none"


def _describe_error(exc: BaseException) -> str:
    if isinstance(exc, BaseExceptionGroup):
        return "; ".join(_describe_error(item) for item in exc.exceptions)
    message = str(exc).strip()
    return f"{type(exc).__name__}: {message}" if message else type(exc).__name__


def _sanitize_process_result(stdout: str, stderr: str) -> str:
    """Keep CLI errors useful without copying arbitrary account output."""
    combined = "\n".join(part.strip() for part in (stdout, stderr) if part.strip())
    if not combined:
        return "no output"
    # Login status includes the account name in a successful response. It is
    # deliberately never included in adapter output.
    if "logged in as" in combined.lower():
        return "CLI reported login state (account details suppressed)"
    return combined[:500]


def check_awesun() -> dict[str, Any]:
    """Check the Linux-side controller without exposing its account identity."""
    executable = shutil.which("awesun-cli")
    if not executable:
        return {
            "ok": False,
            "cli": None,
            "logged_in": False,
            "sessions": [],
            "error": "awesun-cli is not on PATH",
        }

    def run(args: list[str]) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [executable, *args],
            check=False,
            capture_output=True,
            text=True,
            timeout=30,
        )

    try:
        login = run(["login", "status", "-o", "json"])
        login_text = (login.stdout or "").strip()
        logged_in = login.returncode == 0 and login_text.lower().startswith("logged in")
        if not logged_in:
            return {
                "ok": False,
                "cli": executable,
                "logged_in": False,
                "sessions": [],
                "error": "awesun-cli login status is not active; authenticate before continuing",
            }
    except (OSError, subprocess.TimeoutExpired) as exc:
        return {
            "ok": False,
            "cli": executable,
            "logged_in": False,
            "sessions": [],
            "error": _describe_error(exc),
        }

    sessions: list[dict[str, Any]] = []
    sessions_error: str | None = None
    try:
        listing = run(["session", "ls", "-o", "json"])
        if listing.returncode == 0:
            parsed = json.loads(listing.stdout or "[]")
            if isinstance(parsed, list):
                for item in parsed:
                    if isinstance(item, dict):
                        sessions.append(
                            {
                                "session_id": str(item.get("session_id", "")),
                                "type": str(item.get("type", "")),
                                "status": str(item.get("status", "")),
                            }
                        )
            else:
                sessions_error = "session ls returned non-list JSON"
        else:
            sessions_error = _sanitize_process_result(listing.stdout, listing.stderr)
    except (OSError, subprocess.TimeoutExpired, json.JSONDecodeError) as exc:
        sessions_error = _describe_error(exc)

    return {
        "ok": True,
        "cli": executable,
        "logged_in": True,
        "sessions": sessions,
        "error": sessions_error,
    }


@asynccontextmanager
async def _mcp_session(
    url: str,
    auth_key: str | None,
) -> AsyncIterator[tuple[ClientSession, types.InitializeResult]]:
    headers: dict[str, str] = {}
    if auth_key:
        headers["Authorization"] = f"Bearer {auth_key}"
    client = create_mcp_http_client(headers=headers)
    async with (
        client,
        streamable_http_client(url, http_client=client) as (read_stream, write_stream),
        ClientSession(
            read_stream,
            write_stream,
            client_info=types.Implementation(name=CLIENT_NAME, version=CLIENT_VERSION),
        ) as session,
    ):
        initialization = await session.initialize()
        yield session, initialization


async def _mcp_doctor(
    args: argparse.Namespace,
    requirements: dict[str, Any],
) -> dict[str, Any]:
    endpoint = resolve_endpoint(args)
    auth_key, auth_source = resolve_auth(args)
    expected = requirements["windows_mcp"]
    required_tools = set(expected.get("required_tools", []))

    result: dict[str, Any] = {
        "url": endpoint,
        "auth": auth_source,
        "connected": False,
        "server": None,
        "tools": [],
        "missing_tools": sorted(required_tools),
        "package_version_expected": expected.get("version"),
        "version_note": (
            "The server-reported version is not the Windows-MCP package version. "
            "Verify the pinned package version with windows/bootstrap.ps1 -Mode Check."
        ),
        "hint": None,
        "error": None,
    }

    try:
        async with _mcp_session(endpoint, auth_key) as (session, initialization):
            tools_result = await session.list_tools()
            tool_names = sorted(tool.name for tool in tools_result.tools)
            server_info = initialization.server_info
            server_version = getattr(server_info, "version", None) or None
            result.update(
                {
                    "connected": True,
                    "server": {
                        "name": getattr(server_info, "name", None),
                        "reported_version": server_version,
                        "protocol_version": initialization.protocol_version,
                    },
                    "tools": tool_names,
                    "missing_tools": sorted(required_tools - set(tool_names)),
                }
            )
            if result["missing_tools"]:
                result["hint"] = (
                    "Missing tools often mean a bare `uvx windows-mcp serve` selected an older "
                    "package on Python <3.14. Use the bootstrap, or pin --python 3.14 and "
                    "--from windows-mcp==0.9.1."
                )
    except Exception as exc:  # noqa: BLE001 - convert any transport failure into JSON
        result["error"] = _describe_error(exc)

    return result


def doctor_payload(
    args: argparse.Namespace,
    *,
    awesun_status: Callable[[], dict[str, Any]] | None = None,
) -> dict[str, Any]:
    requirements = load_requirements()
    awesun = (awesun_status or check_awesun)()
    windows_mcp = asyncio.run(_mcp_doctor(args, requirements))
    ready = bool(
        awesun.get("ok")
        and windows_mcp.get("connected")
        and not windows_mcp.get("missing_tools")
    )
    return {
        "ready": ready,
        "awesun": awesun,
        "windows_mcp": windows_mcp,
        "requirements": {
            "version": requirements["windows_mcp"].get("version"),
            "python_requires": requirements["windows_mcp"].get("python_requires"),
            "python_version": requirements["windows_mcp"].get("python_version"),
            "transport": requirements["windows_mcp"].get("transport"),
            "required_tools": requirements["windows_mcp"].get("required_tools", []),
            "excluded_tools": requirements["windows_mcp"].get("excluded_tools", []),
        },
    }


async def _tools_payload(args: argparse.Namespace) -> dict[str, Any]:
    endpoint = resolve_endpoint(args)
    auth_key, auth_source = resolve_auth(args)
    async with _mcp_session(endpoint, auth_key) as (session, initialization):
        tools_result = await session.list_tools()
        server_info = initialization.server_info
        return {
            "url": endpoint,
            "auth": auth_source,
            "server": {
                "name": getattr(server_info, "name", None),
                "reported_version": getattr(server_info, "version", None) or None,
                "protocol_version": initialization.protocol_version,
            },
            "tools": sorted(tool.name for tool in tools_result.tools),
        }


def _image_extension(mime_type: str | None) -> str:
    return {
        "image/png": ".png",
        "image/jpeg": ".jpg",
        "image/webp": ".webp",
        "image/gif": ".gif",
    }.get((mime_type or "").lower(), ".bin")


def tool_result_payload(
    result: types.CallToolResult,
    *,
    image_dir: Path | None = None,
) -> dict[str, Any]:
    """Convert an MCP result into bounded JSON and image files."""
    output: list[dict[str, Any]] = []
    saved_images = 0
    resolved_image_dir: Path | None = image_dir
    for item in result.content:
        item_type = getattr(item, "type", None)
        if item_type == "text":
            output.append({"type": "text", "text": getattr(item, "text", "")})
        elif item_type == "image":
            data = getattr(item, "data", "")
            mime_type = getattr(item, "mime_type", None)
            try:
                raw = base64.b64decode(data, validate=True)
            except (ValueError, TypeError) as exc:
                raise AdapterError(f"invalid base64 image content: {exc}") from exc
            if resolved_image_dir is None:
                resolved_image_dir = Path(
                    tempfile.mkdtemp(prefix="use-remote-windows-")
                )
            resolved_image_dir.mkdir(parents=True, exist_ok=True)
            saved_images += 1
            path = (
                resolved_image_dir
                / f"image-{saved_images}{_image_extension(mime_type)}"
            )
            path.write_bytes(raw)
            output.append(
                {
                    "type": "image",
                    "path": str(path.resolve()),
                    "mimeType": mime_type,
                    "bytes": len(raw),
                }
            )
        else:
            dumped = item.model_dump(mode="json", exclude_none=True)
            if isinstance(dumped.get("data"), str) and len(dumped["data"]) > 1024:
                dumped["data"] = "<omitted>"
            output.append(dumped)

    payload: dict[str, Any] = {
        "isError": bool(getattr(result, "is_error", False)),
        "content": output,
    }
    structured = getattr(result, "structured_content", None)
    if structured is not None:
        payload["structuredContent"] = structured
    return payload


async def _call_payload(
    args: argparse.Namespace, arguments: dict[str, Any]
) -> dict[str, Any]:
    endpoint = resolve_endpoint(args)
    auth_key, auth_source = resolve_auth(args)
    async with _mcp_session(endpoint, auth_key) as (session, _initialization):
        result = await session.call_tool(
            args.tool,
            arguments,
            read_timeout_seconds=float(args.timeout),
        )
        result_payload = tool_result_payload(
            result,
            image_dir=Path(args.image_dir).expanduser().resolve()
            if args.image_dir
            else None,
        )
        return {
            "ok": not result_payload["isError"],
            "tool": args.tool,
            "url": endpoint,
            "auth": auth_source,
            "result": result_payload,
        }


def _parse_arguments(raw: str) -> dict[str, Any]:
    try:
        value = json.loads(raw)
    except json.JSONDecodeError as exc:
        raise AdapterError(f"--args must be valid JSON: {exc}") from exc
    if not isinstance(value, dict):
        raise AdapterError("--args must be a JSON object")
    return value


def _common_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(add_help=False)
    parser.add_argument("--url", help=f"Streamable HTTP MCP URL (default: ${URL_ENV})")
    parser.add_argument(
        "--state-file",
        help=(
            "Bootstrap state file written by bootstrap_remote_windows.py "
            f"(default: ${STATE_ENV} or ~/.config/use-remote-windows/state.json)"
        ),
    )
    parser.add_argument(
        "--auth-key-file",
        help=f"File containing the Windows-MCP bearer token (default: ${AUTH_FILE_ENV})",
    )
    parser.add_argument(
        "--auth-key-config",
        help=f"Windows-MCP config.toml to read server.auth_key from (default: ${AUTH_CONFIG_ENV})",
    )
    parser.add_argument(
        "--allow-non-loopback",
        action="store_true",
        help="Permit an MCP URL outside loopback (normally unnecessary)",
    )
    return parser


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="remote_windows.py",
        description="Local adapter for the use-remote-windows skill.",
    )
    parser.add_argument("--version", action="version", version=CLIENT_VERSION)
    subparsers = parser.add_subparsers(dest="command", required=True)

    doctor_parser = subparsers.add_parser(
        "doctor",
        parents=[_common_parser()],
        help="Check the AweSun host and the required Windows-MCP endpoint",
    )
    doctor_parser.set_defaults(handler="doctor")

    tools_parser = subparsers.add_parser(
        "tools",
        parents=[_common_parser()],
        help="List tools exposed by Windows-MCP",
    )
    tools_parser.set_defaults(handler="tools")

    call_parser = subparsers.add_parser(
        "call",
        parents=[_common_parser()],
        help="Call one Windows-MCP tool and print a JSON result",
    )
    call_parser.add_argument("tool", help="Windows-MCP tool name, for example Snapshot")
    call_parser.add_argument(
        "--args", default="{}", help="Tool arguments as a JSON object"
    )
    call_parser.add_argument(
        "--timeout",
        type=float,
        default=120.0,
        help="Per-call read timeout in seconds (default: 120)",
    )
    call_parser.add_argument(
        "--image-dir",
        help="Directory for image content (default: a new temporary directory)",
    )
    call_parser.set_defaults(handler="call")

    return parser


def main(argv: list[str] | None = None) -> int:
    logging.getLogger("mcp").setLevel(logging.WARNING)
    logging.getLogger("httpx").setLevel(logging.WARNING)
    logging.getLogger("httpx2").setLevel(logging.WARNING)
    parser = build_parser()
    args = parser.parse_args(argv)
    try:
        if args.handler == "doctor":
            payload = doctor_payload(args)
            print(json.dumps(payload, ensure_ascii=False, indent=2))
            return 0 if payload["ready"] else 1
        if args.handler == "tools":
            payload = asyncio.run(_tools_payload(args))
            print(json.dumps(payload, ensure_ascii=False, indent=2))
            return 0
        arguments = _parse_arguments(args.args)
        payload = asyncio.run(_call_payload(args, arguments))
        print(json.dumps(payload, ensure_ascii=False, indent=2, default=str))
        return 0 if payload["ok"] else 1
    except AdapterError as exc:
        print(
            json.dumps({"ok": False, "error": str(exc)}, ensure_ascii=False, indent=2)
        )
        return 2
    except Exception as exc:  # noqa: BLE001 - top-level CLI boundary reports JSON
        print(
            json.dumps(
                {"ok": False, "error": _describe_error(exc)},
                ensure_ascii=False,
                indent=2,
            )
        )
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
