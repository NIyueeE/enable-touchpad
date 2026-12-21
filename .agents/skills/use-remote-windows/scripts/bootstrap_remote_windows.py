#!/usr/bin/env python3
# /// script
# requires-python = ">=3.11"
# ///
"""Linux-side bootstrap helper for the use-remote-windows skill.

The helper owns the AweSun plumbing that is easy to get wrong: session
selection, staged file transfer, Check output capture, the authenticated config
transfer, the dynamic forward port and a non-secret state file. It does not
install Windows-MCP unless the user has explicitly approved provisioning; the
install command requires --user-approved-install.
"""

from __future__ import annotations

import argparse
import http.client
import json
import ntpath
import os
import re
import shutil
import stat
import subprocess
import tempfile
import time
import tomllib
import uuid
from pathlib import Path
from typing import Any

SKILL_ROOT = Path(__file__).resolve().parents[1]
REQUIREMENTS_PATH = SKILL_ROOT / "windows" / "requirements.json"
BOOTSTRAP_PATH = SKILL_ROOT / "windows" / "bootstrap.ps1"
STATE_ENV = "WINDOWS_MCP_STATE"
HOST_ACCESS_ENV = "AWESUN_HOST_ACCESS_FILE"
VERSION = "0.3.1"

DEFAULT_STATE_NAME = "state.json"
DEFAULT_HOST_ACCESS_NAME = "awesun-host-access.key"
REMOTE_STAGING_NAME = "use-remote-windows"
CHECK_NAME = "bootstrap-check.json"
SESSION_TYPES = {
    "cmd": {"cmd", "cmd2"},
    "file": {"file"},
    "forward": {"forward"},
}


class BootstrapError(RuntimeError):
    """An operational failure with an optional machine-readable next action."""

    def __init__(self, message: str, next_action: str | None = None) -> None:
        super().__init__(message)
        self.next_action = next_action


def _utc_now() -> str:
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())


def _config_root() -> Path:
    override = os.environ.get("XDG_CONFIG_HOME")
    base = Path(override).expanduser() if override else Path.home() / ".config"
    return base / "use-remote-windows"


def _default_state_path() -> Path:
    return _config_root() / DEFAULT_STATE_NAME


def _default_host_access_path() -> Path:
    return _config_root() / DEFAULT_HOST_ACCESS_NAME


def _resolve_state_path(args: argparse.Namespace) -> Path:
    explicit = getattr(args, "state_file", None) or os.environ.get(STATE_ENV)
    return Path(explicit).expanduser() if explicit else _default_state_path()


def _resolve_host_access_path(args: argparse.Namespace) -> tuple[Path, bool]:
    explicit = getattr(args, "host_access_file", None) or os.environ.get(
        HOST_ACCESS_ENV
    )
    if explicit:
        return Path(explicit).expanduser(), True
    return _default_host_access_path(), False


def _ensure_parent(path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)


def _write_private_text(path: Path, text: str) -> None:
    _ensure_parent(path)
    fd, temporary = tempfile.mkstemp(
        dir=path.parent, prefix=f".{path.name}.", text=True
    )
    try:
        os.fchmod(fd, 0o600)
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as handle:
            handle.write(text)
        os.replace(temporary, path)
        os.chmod(path, 0o600)
    except BaseException:
        Path(temporary).unlink(missing_ok=True)
        raise


def _write_private_bytes(path: Path, data: bytes) -> None:
    _ensure_parent(path)
    fd, temporary = tempfile.mkstemp(dir=path.parent, prefix=f".{path.name}.")
    try:
        os.fchmod(fd, 0o600)
        with os.fdopen(fd, "wb") as handle:
            handle.write(data)
        os.replace(temporary, path)
        os.chmod(path, 0o600)
    except BaseException:
        Path(temporary).unlink(missing_ok=True)
        raise


def _load_state(path: Path) -> dict[str, Any]:
    if not path.exists():
        return {}
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise BootstrapError(
            f"cannot read state file {path}: {exc}; use a new or repaired state file",
            "fix_state",
        ) from exc
    if not isinstance(data, dict):
        raise BootstrapError(f"state file {path} is not a JSON object", "fix_state")
    return data


def _save_state(path: Path, state: dict[str, Any]) -> None:
    state["schema"] = 1
    state["updated_at"] = _utc_now()
    _write_private_text(path, json.dumps(state, ensure_ascii=False, indent=2) + "\n")


def _bounded(text: str, *, secret: str | None = None, limit: int = 1200) -> str:
    if secret:
        text = text.replace(secret, "<redacted>")
    text = re.sub(r"(?im)^logged in as .*$", "logged in as <account>", text)
    text = text.strip()
    if len(text) > limit:
        return text[:limit].rstrip() + "\n...<truncated>"
    return text


def _run_subprocess(
    argv: list[str],
    *,
    input_text: str | None = None,
    timeout: float = 60.0,
) -> subprocess.CompletedProcess[str]:
    kwargs: dict[str, Any] = {
        "capture_output": True,
        "text": True,
        "timeout": timeout,
    }
    if input_text is None:
        kwargs["stdin"] = subprocess.DEVNULL
    else:
        kwargs["input"] = input_text
    try:
        return subprocess.run(argv, check=False, **kwargs)
    except subprocess.TimeoutExpired as exc:
        raise BootstrapError(
            f"`{Path(argv[0]).name}` timed out after {timeout:.0f}s",
            "retry",
        ) from exc
    except OSError as exc:
        raise BootstrapError(f"cannot run `{argv[0]}`: {exc}") from exc


def _awesun_path() -> str:
    executable = shutil.which("awesun-cli")
    if not executable:
        raise BootstrapError(
            "awesun-cli is not on PATH; install and authenticate the AweSun CLI first",
            "install_awesun_cli",
        )
    return executable


def _run_awesun(
    args: list[str],
    *,
    password: str | None = None,
    timeout: float = 60.0,
) -> subprocess.CompletedProcess[str]:
    return _run_subprocess(
        [_awesun_path(), *args],
        input_text=f"{password}\n" if password is not None else None,
        timeout=timeout,
    )


def _process_error(
    proc: subprocess.CompletedProcess[str],
    *,
    secret: str | None = None,
    context: str = "awesun-cli",
) -> str:
    return f"{context} failed: {_bounded((proc.stdout or '') + (proc.stderr or ''), secret=secret)}"


def _parse_json(
    proc: subprocess.CompletedProcess[str],
    *,
    context: str,
    secret: str | None = None,
) -> Any:
    if proc.returncode != 0:
        raise BootstrapError(_process_error(proc, secret=secret, context=context))
    try:
        return json.loads((proc.stdout or "").strip())
    except json.JSONDecodeError as exc:
        raise BootstrapError(
            f"{context} did not return JSON: {_bounded(proc.stdout or (proc.stderr or ''), secret=secret)}"
        ) from exc


def _require_login() -> None:
    proc = _run_awesun(["login", "status", "-o", "json"], timeout=30)
    text = (proc.stdout or "").strip()
    if proc.returncode != 0 or not text.lower().startswith("logged in"):
        raise BootstrapError(
            "awesun-cli is not logged in; authenticate it before continuing",
            "login",
        )


def _cli_version() -> str | None:
    try:
        proc = _run_awesun(["--version"], timeout=15)
    except BootstrapError:
        return None
    if proc.returncode != 0:
        return None
    return _bounded(proc.stdout or proc.stderr or "", limit=160) or None


def _require_dependencies() -> dict[str, str | None]:
    for path in (REQUIREMENTS_PATH, BOOTSTRAP_PATH):
        if not path.is_file():
            raise BootstrapError(
                f"skill file missing: {path}",
                "fix_skill",
            )
    uv = shutil.which("uv")
    if not uv:
        raise BootstrapError(
            "uv is not on PATH; install uv before running the adapter",
            "install_uv",
        )
    return {"uv": uv, "awesun_cli": _awesun_path()}


def _list_devices() -> list[dict[str, Any]]:
    proc = _run_awesun(
        ["device", "ls", "--limit", "100", "--page", "1", "-o", "json"],
        timeout=30,
    )
    data = _parse_json(proc, context="device ls")
    if isinstance(data, list):
        rows = data
    elif isinstance(data, dict):
        rows = data.get("list") or data.get("devices") or data.get("items") or []
    else:
        rows = []
    if not isinstance(rows, list):
        raise BootstrapError("device ls returned an unexpected shape", "fix_devices")
    return [row for row in rows if isinstance(row, dict)]


def _device_online(row: dict[str, Any]) -> bool:
    value = row.get("online")
    if value is None:
        value = row.get("status")
    if isinstance(value, bool):
        return value
    if isinstance(value, str):
        return value.strip().lower() in {"true", "1", "yes", "online"}
    return False


def _find_device(remote_id: str) -> dict[str, Any] | None:
    for row in _list_devices():
        if str(row.get("remote_id", "")).strip() == remote_id:
            return row
    return None


def _ensure_device_online(remote_id: str) -> tuple[dict[str, Any], bool]:
    device = _find_device(remote_id)
    if device is not None and _device_online(device):
        return device, False

    refresh = _run_awesun(["config", "clean-cache"], timeout=30)
    time.sleep(1.0)
    device = _find_device(remote_id)
    if device is None:
        detail = ""
        if refresh.returncode != 0:
            detail = f"; cache refresh: {_bounded((refresh.stdout or '') + (refresh.stderr or ''))}"
        raise BootstrapError(
            f"remote id {remote_id} is not in the bound-device list{detail}. "
            "--fastcode cannot open cmd/forward; bind the device or pass its remote id",
            "bind_device",
        )
    if not _device_online(device):
        raise BootstrapError(
            f"bound device {remote_id} is offline; ensure the Windows AweSun client "
            "is running, online and its desktop is unlocked",
            "bring_device_online",
        )
    return device, True


def _list_sessions() -> list[dict[str, Any]]:
    proc = _run_awesun(["session", "ls", "-o", "json"], timeout=30)
    data = _parse_json(proc, context="session ls")
    if not isinstance(data, list):
        raise BootstrapError(
            "session ls returned a non-list JSON value", "fix_sessions"
        )
    return [row for row in data if isinstance(row, dict)]


def _session_matches_kind(kind: str, actual: str) -> bool:
    return actual in SESSION_TYPES.get(kind, set())


def _session_state(
    session_id: str, sessions: list[dict[str, Any]]
) -> dict[str, Any] | None:
    for row in sessions:
        if str(row.get("session_id", "")) == session_id:
            return row
    return None


def _wait_for_connected(kind: str, session_id: str, timeout: float = 10.0) -> None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        row = _session_state(session_id, _list_sessions())
        if (
            row is not None
            and _session_matches_kind(kind, str(row.get("type", "")))
            and str(row.get("status", "")).lower() == "connected"
        ):
            return
        time.sleep(0.5)
    raise BootstrapError(
        f"session {session_id} ({kind}) did not become connected",
        "reconnect_sessions",
    )


def _disconnect_best_effort(session_id: str) -> None:
    try:
        _run_awesun(
            ["session", "disconnect", session_id, "-o", "json"],
            timeout=30,
        )
    except BootstrapError:
        pass


def _connect_session(
    kind: str,
    remote_id: str,
    password: str | None,
) -> str:
    last_error: BootstrapError | None = None
    for attempt in range(2):
        proc = _run_awesun(
            [
                "session",
                "connect",
                "--type",
                kind,
                "--remote-id",
                remote_id,
                "-o",
                "json",
            ],
            password=password,
            timeout=90,
        )
        if proc.returncode != 0:
            message = _process_error(
                proc, secret=password, context=f"{kind} session connect"
            )
            if password is None and any(
                word in message.lower() for word in ("password", "credential", "empty")
            ):
                message += (
                    "; create the private host access file or pass --use-saved-grant "
                    "when the user already saved an AweSun device grant"
                )
                raise BootstrapError(message, "provide_credentials")
            raise BootstrapError(message, "connect_failed")
        try:
            payload = json.loads((proc.stdout or "").strip())
        except json.JSONDecodeError as exc:
            raise BootstrapError(
                f"{kind} session connect did not return JSON: "
                f"{_bounded((proc.stdout or '') + (proc.stderr or ''), secret=password)}",
                "connect_failed",
            ) from exc
        if not isinstance(payload, dict) or not payload.get("session_id"):
            raise BootstrapError(
                f"{kind} session connect returned no session id: "
                f"{_bounded((proc.stdout or '') + (proc.stderr or ''), secret=password)}",
                "connect_failed",
            )
        session_id = str(payload["session_id"])
        try:
            _wait_for_connected(kind, session_id)
            # AweSun can briefly report a fresh session as connected before
            # its command/forward channel is ready. Confirm it stays connected
            # before using it or considering the connection successful.
            time.sleep(1.0)
            _wait_for_connected(kind, session_id, timeout=3.0)
            return session_id
        except BootstrapError as exc:
            last_error = exc
            if attempt == 0:
                # AweSun 1.0.9 can report a new forward session while its
                # session list still shows it disconnected. Retrying creates a
                # live replacement; do not keep the phantom session around.
                _disconnect_best_effort(session_id)
                time.sleep(0.5)
    if last_error is not None:
        raise last_error
    raise BootstrapError(f"{kind} session connect failed", "connect_failed")


def _credential_status(args: argparse.Namespace) -> dict[str, Any]:
    path, explicit = _resolve_host_access_path(args)
    if explicit and not path.is_file():
        raise BootstrapError(
            f"host access file not found: {path}",
            "provide_credentials",
        )
    if path.is_file():
        mode = stat.S_IMODE(path.stat().st_mode)
        if mode & 0o077:
            raise BootstrapError(
                f"host access file {path} is accessible by group/others; "
                f"run chmod 600 {path}",
                "provide_credentials",
            )
        if path.stat().st_size == 0:
            raise BootstrapError(
                f"host access file {path} is empty",
                "provide_credentials",
            )
        return {
            "source": "file",
            "host_access_file": str(path),
            "host_access_file_present": True,
            "host_access_file_mode": f"{mode:04o}",
        }
    if getattr(args, "use_saved_grant", False):
        return {
            "source": "saved_grant",
            "host_access_file": str(path),
            "host_access_file_present": False,
            "host_access_file_mode": None,
        }
    raise BootstrapError(
        "no host access credential is available. Either create a 0600 file at "
        f"{path} (or pass --host-access-file) or use an existing AweSun device grant "
        "with --use-saved-grant. Never paste the password into chat.",
        "provide_credentials",
    )


def _read_host_password(args: argparse.Namespace) -> str | None:
    status = _credential_status(args)
    if status["source"] != "file":
        return None
    path = Path(status["host_access_file"])
    text = path.read_text(encoding="utf-8")
    password = text.rstrip("\r\n")
    if not password:
        raise BootstrapError(f"host access file {path} is empty", "provide_credentials")
    return password


def _exec_marked(session_id: str, command: str, *, timeout: float = 30.0) -> str:
    begin = f"__DSH_BEGIN_{uuid.uuid4().hex}__"
    end = f"__DSH_END_{uuid.uuid4().hex}__"
    wrapped = f"echo {begin} & {command} & echo {end}"
    output = _exec_session(session_id, wrapped, timeout=timeout)
    lines = output.splitlines()
    begin_at = next((i for i, line in enumerate(lines) if line.strip() == begin), None)
    end_at = next((i for i, line in enumerate(lines) if line.strip() == end), None)
    if begin_at is None or end_at is None or end_at <= begin_at:
        raise BootstrapError(
            "session exec did not return the expected marker output: "
            f"{_bounded(output)}",
            "reconnect_sessions",
        )
    return "\n".join(lines[begin_at + 1 : end_at]).strip()


def _session_exec_failed(output: str) -> bool:
    lines = output.splitlines()
    for index, line in enumerate(lines):
        if line.split()[:2] == ["STATUS", "MESSAGE"]:
            for candidate in lines[index + 1 :]:
                status = candidate.strip()
                if not status:
                    continue
                return status.startswith("FAIL")
    return False


def _exec_session(
    session_id: str,
    command: str,
    *,
    timeout: float = 30.0,
    attempts: int = 3,
) -> str:
    last_error = "session exec failed"
    for attempt in range(attempts):
        proc = _run_awesun(
            ["session", "exec", session_id, "cmd", "/c", command],
            timeout=timeout,
        )
        combined = (proc.stdout or "") + (proc.stderr or "")
        if proc.returncode != 0:
            last_error = _process_error(proc, context="session exec")
        elif _session_exec_failed(combined):
            last_error = f"session exec failed: {_bounded(combined)}"
        else:
            return combined
        if attempt + 1 < attempts:
            time.sleep(1.0)
    raise BootstrapError(last_error, "reconnect_sessions")


def _get_hostname(session_id: str) -> str:
    value = _exec_marked(session_id, "hostname").strip()
    if not value:
        raise BootstrapError(
            "session exec returned an empty hostname", "reconnect_sessions"
        )
    return value.casefold()


def _new_session_id(
    kind: str,
    remote_id: str,
    password: str | None,
) -> str:
    return _connect_session(kind, remote_id, password)


def _ensure_sessions(
    state: dict[str, Any],
    state_path: Path,
    remote_id: str,
    password: str | None,
) -> dict[str, str]:
    sessions = _list_sessions()
    recorded = state.get("sessions") if isinstance(state.get("sessions"), dict) else {}
    session_ids: dict[str, str] = {}

    def reuse_or_connect(kind: str) -> str:
        candidate = str(recorded.get(kind, ""))
        row = _session_state(candidate, sessions) if candidate else None
        if (
            row is not None
            and _session_matches_kind(kind, str(row.get("type", "")))
            and str(row.get("status", "")).lower() == "connected"
        ):
            return candidate
        new_id = _new_session_id(kind, remote_id, password)
        if kind == "forward":
            state.pop("forward", None)
            state.pop("mcp_url", None)
        return new_id

    session_ids["cmd"] = reuse_or_connect("cmd")
    hostname = _get_hostname(session_ids["cmd"])
    target = state.setdefault("target", {})
    previous_hostname = str(target.get("hostname", "")).casefold()
    if previous_hostname and previous_hostname != hostname:
        raise BootstrapError(
            "the recorded sessions no longer match the target hostname "
            f"({previous_hostname} -> {hostname}); use a new state file for the new target",
            "fix_state",
        )
    target["hostname"] = hostname
    state["sessions"] = {"cmd": session_ids["cmd"]}
    _save_state(state_path, state)

    for kind in ("file", "forward"):
        session_ids[kind] = reuse_or_connect(kind)
        state["sessions"][kind] = session_ids[kind]
        _save_state(state_path, state)
    return session_ids


def _get_remote_temp(session_id: str) -> str:
    value = _exec_marked(session_id, "echo %TEMP%").strip()
    if not value or ":" not in value or "\n" in value:
        raise BootstrapError(
            f"could not resolve the Windows temp directory: {value!r}",
            "reconnect_sessions",
        )
    return value


def _file_transfer(
    file_session_id: str,
    direction: str,
    *,
    local: Path,
    remote: str,
) -> str:
    proc = _run_awesun(
        [
            "file",
            "transfer",
            file_session_id,
            "--type",
            direction,
            "--local",
            str(local),
            "--remote",
            remote,
            "--override",
            "-o",
            "json",
        ],
        timeout=30,
    )
    payload = _parse_json(proc, context=f"file transfer {direction}")
    if not isinstance(payload, dict) or not payload.get("transfer_id"):
        raise BootstrapError(
            f"file transfer {direction} returned no transfer id: "
            f"{_bounded((proc.stdout or '') + (proc.stderr or ''))}",
            "fix_files",
        )
    return str(payload["transfer_id"])


def _transfer_state(file_session_id: str, transfer_id: str) -> str | None:
    proc = _run_awesun(
        ["file", "transfer", "status", file_session_id, "-o", "json"],
        timeout=30,
    )
    data = _parse_json(proc, context="file transfer status")
    rows = data if isinstance(data, list) else [data]
    for row in rows:
        if isinstance(row, dict) and str(row.get("transfer_id", "")) == transfer_id:
            return str(row.get("state", "")).lower() or None
    return None


def _wait_for_transfer(file_session_id: str, transfer_id: str) -> None:
    deadline = time.monotonic() + 120.0
    while time.monotonic() < deadline:
        state = _transfer_state(file_session_id, transfer_id)
        if state == "finished":
            return
        if state in {"failed", "error", "canceled", "cancelled"}:
            raise BootstrapError(
                f"file transfer {transfer_id} ended as {state}",
                "fix_files",
            )
        time.sleep(0.5)
    raise BootstrapError(
        f"file transfer {transfer_id} did not finish within 120s",
        "fix_files",
    )


def _upload(file_session_id: str, local_path: Path, remote_dir: str) -> None:
    transfer_id = _file_transfer(
        file_session_id,
        "up",
        local=local_path,
        remote=remote_dir,
    )
    _wait_for_transfer(file_session_id, transfer_id)


def _download(
    file_session_id: str,
    remote_path: str,
    local_dir: Path,
    *,
    allow_empty: bool = False,
) -> Path:
    local_dir.mkdir(parents=True, exist_ok=True)
    transfer_id = _file_transfer(
        file_session_id,
        "down",
        local=local_dir,
        remote=remote_path,
    )
    downloaded = local_dir / ntpath.basename(remote_path)
    # AweSun 1.0.9's download state can stay "wait" after a complete file is
    # written, or flip to "finished" before the bytes appear. Poll the local
    # file instead and require two equal, usable observations.
    deadline = time.monotonic() + 120.0
    last_size: int | None = None
    stable = 0
    last_state: str | None = None
    while time.monotonic() < deadline:
        state = _transfer_state(file_session_id, transfer_id)
        last_state = state
        if state in {"failed", "error", "canceled", "cancelled"}:
            raise BootstrapError(
                f"file transfer {transfer_id} ended as {state}",
                "fix_files",
            )
        size = downloaded.stat().st_size if downloaded.is_file() else None
        usable = size is not None and (size > 0 or allow_empty)
        if usable and size == last_size:
            stable += 1
        else:
            stable = 0
        last_size = size
        if stable >= 2:
            return downloaded
        time.sleep(0.25)
    raise BootstrapError(
        f"file transfer {transfer_id} did not produce {downloaded} "
        f"within 120s (state={last_state}, size={last_size})",
        "fix_files",
    )


def _ensure_remote_staging(
    state: dict[str, Any],
    session_ids: dict[str, str],
) -> dict[str, str]:
    temp_dir = _get_remote_temp(session_ids["cmd"])
    remote_dir = ntpath.join(temp_dir, REMOTE_STAGING_NAME)
    mkdir_proc = _run_awesun(
        [
            "file",
            "mkdir",
            session_ids["file"],
            "--path",
            temp_dir,
            "--name",
            REMOTE_STAGING_NAME,
            "-o",
            "json",
        ],
        timeout=30,
    )
    # An already-existing directory is the normal repeat case; the upload below
    # is the authoritative failure check.
    _ = mkdir_proc

    bootstrap_remote = ntpath.join(remote_dir, BOOTSTRAP_PATH.name)
    requirements_remote = ntpath.join(remote_dir, REQUIREMENTS_PATH.name)
    _upload(session_ids["file"], REQUIREMENTS_PATH, remote_dir)
    _upload(session_ids["file"], BOOTSTRAP_PATH, remote_dir)
    remote = {
        "temp": temp_dir,
        "dir": remote_dir,
        "bootstrap": bootstrap_remote,
        "requirements": requirements_remote,
        "check_json": ntpath.join(remote_dir, CHECK_NAME),
    }
    state["remote"] = remote
    return remote


def _run_bootstrap_check(
    session_ids: dict[str, str],
    remote: dict[str, str],
    local_dir: Path,
) -> dict[str, Any]:
    ps = (
        "powershell.exe -NoProfile -ExecutionPolicy Bypass "
        f'-File "{remote["bootstrap"]}" -Mode Check > "{remote["check_json"]}" 2>&1'
    )
    _exec_session(
        session_ids["cmd"],
        ps,
        timeout=180,
    )
    check_file = _download(session_ids["file"], remote["check_json"], local_dir)
    raw = check_file.read_text(encoding="utf-8-sig")
    try:
        payload = json.loads(raw)
    except json.JSONDecodeError as exc:
        raise BootstrapError(
            f"bootstrap Check did not return JSON: {_bounded(raw)}",
            "fix_check",
        ) from exc
    if not isinstance(payload, dict):
        raise BootstrapError(
            "bootstrap Check returned a non-object JSON value", "fix_check"
        )
    return payload


def _next_action(check: dict[str, Any], forward_ready: bool) -> str:
    check_ready = bool(check.get("ready"))
    try:
        check_session_id = int(check.get("session_id") or 0)
    except (TypeError, ValueError):
        check_session_id = 0
    if not check.get("user_interactive", False) or check_session_id == 0:
        return "fix_interactive_session"
    if not check_ready:
        if check.get("server_listening") and not check.get("scheduled_task_installed"):
            return "stop_manual_server"
        return "install_required"
    if not forward_ready:
        return "fix_forward"
    return "run_doctor"


def _auth_config_path(remote_id: str) -> Path:
    safe_id = re.sub(r"[^A-Za-z0-9_.-]", "_", remote_id)
    return _config_root() / f"windows-mcp-{safe_id}.toml"


def _download_auth_config(
    state: dict[str, Any],
    session_ids: dict[str, str],
    remote_id: str,
) -> Path:
    check = state.get("check") or {}
    config_path = check.get("config_path")
    if not config_path:
        raise BootstrapError(
            "bootstrap Check did not report a config path", "fix_config"
        )
    with tempfile.TemporaryDirectory(prefix="use-remote-windows-") as temp_dir:
        downloaded = _download(session_ids["file"], str(config_path), Path(temp_dir))
        raw = downloaded.read_bytes()
    try:
        parsed = tomllib.loads(raw.decode("utf-8-sig"))
    except (UnicodeDecodeError, tomllib.TOMLDecodeError) as exc:
        raise BootstrapError(
            f"downloaded config is not valid TOML: {exc}", "fix_config"
        ) from exc
    server = parsed.get("server") if isinstance(parsed, dict) else None
    key = server.get("auth_key") if isinstance(server, dict) else None
    if not isinstance(key, str) or not key.strip():
        raise BootstrapError("downloaded config has no server.auth_key", "fix_config")
    destination = _auth_config_path(remote_id)
    _write_private_bytes(destination, raw)
    return destination


def _read_auth_key(config_path: Path) -> str | None:
    try:
        parsed = tomllib.loads(config_path.read_text(encoding="utf-8-sig"))
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError):
        return None
    server = parsed.get("server") if isinstance(parsed, dict) else None
    key = server.get("auth_key") if isinstance(server, dict) else None
    if not isinstance(key, str) or not key.strip():
        return None
    return key


def _awesun_listener_ports() -> list[int]:
    try:
        proc = subprocess.run(
            ["ss", "-ltnpH"],
            check=False,
            capture_output=True,
            text=True,
            timeout=5,
        )
    except (OSError, subprocess.SubprocessError):
        return []
    if proc.returncode != 0:
        return []
    ports: set[int] = set()
    for line in proc.stdout.splitlines():
        if "awesun-cli" not in line:
            continue
        fields = line.split()
        if len(fields) < 5 or fields[0] != "LISTEN":
            continue
        address, _, port_text = fields[3].rpartition(":")
        if address not in {"127.0.0.1", "[::1]", "localhost"}:
            continue
        if port_text.isdigit():
            ports.add(int(port_text))
    return sorted(ports)


def _is_windows_mcp_initialize(payload: Any) -> bool:
    if not isinstance(payload, dict):
        return False
    result = payload.get("result")
    if not isinstance(result, dict):
        return False
    server = result.get("serverInfo")
    return isinstance(server, dict) and server.get("name") == "windows-mcp"


def _probe_windows_mcp(local_port: int, auth_key: str, *, timeout: float = 1.0) -> bool:
    body = json.dumps(
        {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2025-11-25",
                "capabilities": {},
                "clientInfo": {"name": "use-remote-windows-probe", "version": VERSION},
            },
        }
    )
    conn = http.client.HTTPConnection("127.0.0.1", local_port, timeout=timeout)
    try:
        conn.request(
            "POST",
            "/mcp",
            body=body,
            headers={
                "Content-Type": "application/json",
                "Accept": "application/json, text/event-stream",
                "Authorization": f"Bearer {auth_key}",
            },
        )
        response = conn.getresponse()
        if response.status != 200:
            return False
        content_type = (response.getheader("Content-Type") or "").lower()
        if "text/event-stream" in content_type:
            for _ in range(64):
                line = response.readline(65536)
                if not line:
                    return False
                text = line.decode("utf-8", "replace").strip()
                if not text.startswith("data:"):
                    continue
                try:
                    payload = json.loads(text[5:].strip())
                except json.JSONDecodeError:
                    continue
                return _is_windows_mcp_initialize(payload)
            return False
        if "application/json" in content_type:
            try:
                payload = json.loads(response.read(65536))
            except (json.JSONDecodeError, UnicodeDecodeError):
                return False
            return _is_windows_mcp_initialize(payload)
        return False
    except (OSError, http.client.HTTPException):
        return False
    finally:
        conn.close()


def _wait_for_windows_mcp(local_port: int, auth_key: str) -> bool:
    for attempt in range(4):
        if attempt:
            time.sleep(0.25 * attempt)
        if _probe_windows_mcp(local_port, auth_key):
            return True
    return False


def _find_restored_forward(
    state: dict[str, Any],
    remote_port: int,
    auth_key: str,
    ports: list[int] | None = None,
) -> dict[str, Any] | None:
    candidates = list(ports) if ports is not None else _awesun_listener_ports()
    if not candidates:
        return None
    existing = state.get("forward")
    previous_port = existing.get("local_port") if isinstance(existing, dict) else None
    if isinstance(previous_port, int) and previous_port in candidates:
        candidates.remove(previous_port)
        candidates.insert(0, previous_port)
    for port in candidates:
        if _probe_windows_mcp(port, auth_key):
            forward: dict[str, Any] = {
                "source": "restored",
                "remote_port": remote_port,
                "local_port": port,
                "local_address": "127.0.0.1",
            }
            if isinstance(existing, dict):
                if existing.get("channel_id"):
                    forward["channel_id"] = existing["channel_id"]
                if existing.get("address"):
                    forward["address"] = existing["address"]
            return forward
    return None


def _configure_forward(
    state: dict[str, Any],
    session_ids: dict[str, str],
    remote_port: int,
) -> dict[str, Any]:
    auth_config = state.get("auth_key_config")
    auth_key = _read_auth_key(Path(auth_config)) if auth_config else None
    if auth_key is None:
        raise BootstrapError(
            "downloaded config has no readable server.auth_key", "fix_config"
        )
    listeners = _awesun_listener_ports()
    restored = _find_restored_forward(state, remote_port, auth_key, listeners)
    if restored is None and listeners:
        time.sleep(0.5)
        restored = _find_restored_forward(
            state, remote_port, auth_key, _awesun_listener_ports()
        )
    if restored is not None:
        state["forward"] = restored
        state["mcp_url"] = f"http://127.0.0.1:{restored['local_port']}/mcp/"
        return restored

    channel = f"windows-mcp-{uuid.uuid4().hex[:8]}"
    failures: list[str] = []
    for address in ("localhost", "localhost."):
        channels = json.dumps(
            [{"channel_id": channel, "address": address, "port": remote_port}]
        )
        proc = _run_awesun(
            [
                "forward",
                "config",
                session_ids["forward"],
                "--channels",
                channels,
                "-o",
                "json",
            ],
            timeout=30,
        )
        combined = (proc.stdout or "") + (proc.stderr or "")
        payload: Any = None
        if proc.returncode == 0:
            try:
                payload = json.loads((proc.stdout or "").strip())
            except json.JSONDecodeError:
                payload = None
        rows = payload if isinstance(payload, list) else [payload]
        local_port = None
        for row in rows:
            if isinstance(row, dict) and str(row.get("channel_id")) == channel:
                value = row.get("local_port")
                if isinstance(value, int) or (
                    isinstance(value, str) and value.isdigit()
                ):
                    local_port = int(value)
        if local_port is None:
            failures.append(f"{address}: {_bounded(combined)}")
            continue
        if not _wait_for_windows_mcp(local_port, auth_key):
            raise BootstrapError(
                f"{address}: configured local port {local_port} did not answer "
                "as the authenticated Windows-MCP server",
                "fix_forward",
            )
        forward = {
            "source": "configured",
            "channel_id": channel,
            "address": address,
            "remote_port": remote_port,
            "local_port": local_port,
            "local_address": "127.0.0.1",
        }
        state["forward"] = forward
        state["mcp_url"] = f"http://127.0.0.1:{local_port}/mcp/"
        return forward
    raise BootstrapError(
        "forward config failed: "
        + " | ".join(failures)
        + ". Reset the remote AweSun forward state instead of adding more aliases",
        "fix_forward",
    )


def _summary(
    state_path: Path,
    state: dict[str, Any],
    *,
    command: str,
    ok: bool,
    error: str | None = None,
) -> dict[str, Any]:
    summary: dict[str, Any] = {
        "ok": ok,
        "command": command,
        "remote_id": state.get("remote_id"),
        "target": state.get("target"),
        "sessions": state.get("sessions"),
        "check_ready": bool((state.get("check") or {}).get("ready")),
        "forward_ready": bool(state.get("mcp_url")),
        "forward": state.get("forward"),
        "mcp_url": state.get("mcp_url"),
        "auth_config": state.get("auth_key_config"),
        "next_action": state.get("next_action"),
        "state_file": str(state_path),
        "check": state.get("check"),
    }
    if error:
        summary["error"] = error
    return summary


def _stage(args: argparse.Namespace) -> tuple[Path, dict[str, Any]]:
    state_path = _resolve_state_path(args)
    state = _load_state(state_path)
    credential = _credential_status(args)
    _require_login()
    _require_dependencies()
    remote_id = _resolve_remote_id(args, state)
    device, refreshed = _ensure_device_online(remote_id)
    state["remote_id"] = remote_id
    state.setdefault("target", {})["name"] = device.get("name")
    state["credential_source"] = credential["source"]
    state["device_cache_refreshed"] = refreshed

    access_credential = _read_host_password(args)
    session_ids = _ensure_sessions(state, state_path, remote_id, access_credential)
    remote = _ensure_remote_staging(state, session_ids)
    _save_state(state_path, state)
    with tempfile.TemporaryDirectory(prefix="use-remote-windows-") as temp_dir:
        check = _run_bootstrap_check(session_ids, remote, Path(temp_dir))
    state["check"] = check
    _save_state(state_path, state)
    return state_path, state


def _resolve_remote_id(args: argparse.Namespace, state: dict[str, Any]) -> str:
    requested = str(getattr(args, "remote_id", "") or "").strip()
    stored = str(state.get("remote_id", "")).strip() if state else ""
    if requested and stored and requested != stored:
        raise BootstrapError(
            f"state file belongs to remote id {stored}, not {requested}; use a separate state file",
            "fix_state",
        )
    if requested:
        return requested
    if stored:
        return stored
    raise BootstrapError(
        "no remote id; pass --remote-id for a bound Windows device",
        "provide_remote_id",
    )


def _finalize_ready(
    state_path: Path,
    state: dict[str, Any],
    session_ids: dict[str, str],
    remote_id: str,
    *,
    command: str = "prepare",
) -> dict[str, Any]:
    check = state.get("check") or {}
    if not check.get("ready"):
        raise BootstrapError(
            "cannot finalize a target whose Check result is not ready",
            "install_required",
        )
    try:
        auth_config = _download_auth_config(state, session_ids, remote_id)
    except BootstrapError as exc:
        state["next_action"] = exc.next_action or "fix_config"
        _save_state(state_path, state)
        raise
    state["auth_key_config"] = str(auth_config)
    state["next_action"] = "fix_forward"
    _save_state(state_path, state)
    requirements = _load_requirements()
    try:
        _configure_forward(state, session_ids, int(requirements["windows_mcp"]["port"]))
    except BootstrapError as exc:
        state["next_action"] = exc.next_action or "fix_forward"
        state["forward_error"] = str(exc)
        _save_state(state_path, state)
        raise
    state.pop("forward_error", None)
    state["next_action"] = "run_doctor"
    state["last_check_summary"] = {
        "ready": bool(check.get("ready")),
        "server_listening": bool(check.get("server_listening")),
        "windows_mcp_installed_version": check.get("windows_mcp_installed_version"),
    }
    _save_state(state_path, state)
    return _summary(state_path, state, command=command, ok=True)


def _load_requirements() -> dict[str, Any]:
    try:
        data = json.loads(REQUIREMENTS_PATH.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as exc:
        raise BootstrapError(
            f"cannot read requirements manifest: {exc}", "fix_skill"
        ) from exc
    if not isinstance(data, dict) or not isinstance(data.get("windows_mcp"), dict):
        raise BootstrapError(
            "requirements manifest is missing windows_mcp", "fix_skill"
        )
    return data


def cmd_preflight(args: argparse.Namespace) -> dict[str, Any]:
    state_path = _resolve_state_path(args)
    state = _load_state(state_path)
    credential = _credential_status(args)
    _require_login()
    dependencies = _require_dependencies()
    remote_id = _resolve_remote_id(args, state)
    device, refreshed = _ensure_device_online(remote_id)
    registry = _load_requirements()
    return {
        "ok": True,
        "command": "preflight",
        "remote_id": remote_id,
        "device": {
            "name": device.get("name"),
            "online": True,
            "cache_refreshed": refreshed,
        },
        "controller": {
            "awesun_cli": dependencies["awesun_cli"],
            "version": _cli_version(),
            "logged_in": True,
            "session_count": len(_list_sessions()),
            "uv": dependencies["uv"],
        },
        "credential": credential,
        "requirements_version": registry["windows_mcp"].get("version"),
        "state_file": str(state_path),
        "state_exists": state_path.exists(),
        "next_action": "prepare",
    }


def cmd_prepare(args: argparse.Namespace) -> dict[str, Any]:
    state_path, state = _stage(args)
    check = state.get("check") or {}
    if not check.get("ready"):
        next_action = _next_action(check, False)
        state["next_action"] = next_action
        if next_action in {"install_required", "stop_manual_server"}:
            _save_state(state_path, state)
            return _summary(state_path, state, command="prepare", ok=True)
        _save_state(state_path, state)
        raise BootstrapError(
            "bootstrap Check completed but requires attention: "
            f"{_bounded(json.dumps(check, ensure_ascii=False))}",
            next_action,
        )
    try:
        payload = _finalize_ready(
            state_path,
            state,
            state["sessions"],
            state["remote_id"],
            command="prepare",
        )
    except BootstrapError as exc:
        state["next_action"] = exc.next_action or "fix_forward"
        _save_state(state_path, state)
        raise
    return payload


def _install_script_text(
    bootstrap: str,
    stdout: str,
    stderr: str,
    exit_file: str,
    *,
    unattended: bool,
    keep_telemetry: bool,
) -> str:
    def quote(value: str) -> str:
        return "'" + value.replace("'", "''") + "'"

    extra = ""
    if unattended:
        extra += "\n$psArgs += '-Unattended'"
    if keep_telemetry:
        extra += "\n$psArgs += '-KeepTelemetry'"
    return f"""$ErrorActionPreference = 'Stop'
$bootstrap = {quote(bootstrap)}
$stdout = {quote(stdout)}
$stderr = {quote(stderr)}
$exitFile = {quote(exit_file)}
$psArgs = @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', ('"' + $bootstrap + '"'), '-Mode', 'Install'){extra}
$code = 1
try {{
    $process = Start-Process -FilePath 'powershell.exe' -ArgumentList $psArgs `
        -RedirectStandardOutput $stdout -RedirectStandardError $stderr `
        -WindowStyle Hidden -PassThru -Wait
    $code = $process.ExitCode
}} catch {{
    try {{ $_ | Out-File -LiteralPath $stderr -Append -Encoding UTF8 }} catch {{}}
    $code = 1
}}
Set-Content -LiteralPath $exitFile -Value $code -Encoding ASCII
"""


def _launcher_script_text(worker: str) -> str:
    quoted = worker.replace("'", "''")
    return f"""$worker = '{quoted}'
$quotedWorker = '"' + $worker + '"'
Start-Process -FilePath 'powershell.exe' `
    -ArgumentList @('-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', $quotedWorker) `
    -WindowStyle Hidden
"""


def _remote_names(file_session_id: str, remote_dir: str) -> set[str]:
    proc = _run_awesun(
        ["file", "ls", file_session_id, "--path", remote_dir, "-o", "json"],
        timeout=30,
    )
    data = _parse_json(proc, context="file ls")
    rows = data if isinstance(data, list) else []
    return {str(row.get("name", "")) for row in rows if isinstance(row, dict)}


def _run_install_async(
    args: argparse.Namespace,
    state_path: Path,
    state: dict[str, Any],
    session_ids: dict[str, str],
    remote: dict[str, str],
) -> dict[str, Any]:
    attempt = uuid.uuid4().hex[:12]
    worker_name = f"install-worker-{attempt}.ps1"
    launcher_name = f"launch-install-{attempt}.ps1"
    stdout_name = f"install-{attempt}.json"
    stderr_name = f"install-{attempt}.err"
    exit_name = f"install-{attempt}.exit"
    remote_worker = ntpath.join(remote["dir"], worker_name)
    remote_launcher = ntpath.join(remote["dir"], launcher_name)
    remote_stdout = ntpath.join(remote["dir"], stdout_name)
    remote_stderr = ntpath.join(remote["dir"], stderr_name)
    remote_exit = ntpath.join(remote["dir"], exit_name)

    worker_text = _install_script_text(
        remote["bootstrap"],
        remote_stdout,
        remote_stderr,
        remote_exit,
        unattended=bool(getattr(args, "unattended", False)),
        keep_telemetry=bool(getattr(args, "keep_telemetry", False)),
    )
    launcher_text = _launcher_script_text(remote_worker)
    with tempfile.TemporaryDirectory(prefix="use-remote-windows-") as temp_dir:
        local_worker = Path(temp_dir) / worker_name
        local_launcher = Path(temp_dir) / launcher_name
        local_worker.write_text(worker_text, encoding="utf-8-sig")
        local_launcher.write_text(launcher_text, encoding="utf-8-sig")
        _upload(session_ids["file"], local_worker, remote["dir"])
        _upload(session_ids["file"], local_launcher, remote["dir"])

    _exec_session(
        session_ids["cmd"],
        f'powershell.exe -NoProfile -ExecutionPolicy Bypass -File "{remote_launcher}"',
        timeout=60,
    )

    deadline = time.monotonic() + float(getattr(args, "install_timeout", 600.0))
    while time.monotonic() < deadline:
        names = _remote_names(session_ids["file"], remote["dir"])
        if exit_name in names:
            break
        time.sleep(2.0)
    else:
        raise BootstrapError(
            f"install did not finish within {getattr(args, 'install_timeout', 600.0):.0f}s; "
            f"inspect {remote_exit} through the AweSun file session",
            "check_install",
        )

    with tempfile.TemporaryDirectory(prefix="use-remote-windows-") as temp_dir:
        local_dir = Path(temp_dir)
        exit_file = _download(session_ids["file"], remote_exit, local_dir)
        stdout_file = _download(
            session_ids["file"], remote_stdout, local_dir, allow_empty=True
        )
        stderr_file = _download(
            session_ids["file"], remote_stderr, local_dir, allow_empty=True
        )
        exit_code = int(exit_file.read_text(encoding="ascii").strip())
        stdout_text = stdout_file.read_text(encoding="utf-8-sig")
        stderr_text = stderr_file.read_text(encoding="utf-8-sig")

    state["last_install"] = {
        "attempt": attempt,
        "at": _utc_now(),
        "exit_code": exit_code,
        "stdout": stdout_name,
        "stderr": stderr_name,
    }
    _save_state(state_path, state)
    if exit_code != 0:
        detailed = _bounded(stdout_text + "\n" + stderr_text)
        raise BootstrapError(
            f"bootstrap Install exited {exit_code}: {detailed}",
            "fix_install",
        )
    try:
        install_result = json.loads(stdout_text)
    except json.JSONDecodeError as exc:
        raise BootstrapError(
            f"bootstrap Install did not return JSON: {_bounded(stdout_text + stderr_text)}",
            "fix_install",
        ) from exc
    state["install_result"] = (
        install_result if isinstance(install_result, dict) else None
    )
    _save_state(state_path, state)
    return state


def cmd_install(args: argparse.Namespace) -> dict[str, Any]:
    if not getattr(args, "user_approved_install", False):
        raise BootstrapError(
            "install requires explicit user approval; pass --user-approved-install "
            "only after the user has approved installing and persisting Windows-MCP",
            "get_install_approval",
        )

    state_path, state = _stage(args)
    check = state.get("check") or {}
    if check.get("ready"):
        return _finalize_ready(
            state_path,
            state,
            state["sessions"],
            state["remote_id"],
            command="install",
        )

    next_action = _next_action(check, False)
    state["next_action"] = next_action
    _save_state(state_path, state)
    if next_action != "install_required":
        hint = {
            "stop_manual_server": (
                "stop the unmanaged Windows-MCP process holding port 8000, "
                "then rerun prepare and install"
            ),
            "fix_interactive_session": (
                "sign in to the interactive Windows desktop, then rerun prepare"
            ),
            "fix_check": "rerun prepare and inspect the Check diagnostics",
        }.get(next_action, f"resolve {next_action} and rerun prepare")
        raise BootstrapError(
            f"install cannot proceed: {hint}",
            next_action,
        )

    _run_install_async(args, state_path, state, state["sessions"], state["remote"])

    state_path, state = _stage(args)
    check = state.get("check") or {}
    if not check.get("ready"):
        next_action = _next_action(check, False)
        state["next_action"] = next_action
        _save_state(state_path, state)
        raise BootstrapError(
            "bootstrap Install completed but Check is still not ready; "
            f"resolve {next_action} and rerun prepare",
            next_action,
        )
    return _finalize_ready(
        state_path,
        state,
        state["sessions"],
        state["remote_id"],
        command="install",
    )


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="bootstrap_remote_windows.py",
        description="Bootstrap a Windows target for the use-remote-windows skill.",
    )
    parser.add_argument("--version", action="version", version=VERSION)
    subparsers = parser.add_subparsers(dest="command", required=True)

    def add_common(p: argparse.ArgumentParser) -> None:
        p.add_argument(
            "--remote-id",
            help="Bound-device remote id; defaults to the one in the state file",
        )
        p.add_argument(
            "--state-file",
            help=(
                "Bootstrap state path (default: $WINDOWS_MCP_STATE or "
                f"$HOME/.config/use-remote-windows/{DEFAULT_STATE_NAME})"
            ),
        )
        p.add_argument(
            "--host-access-file",
            help=(
                "Private 0600 file containing the host access password "
                f"(default: $AWESUN_HOST_ACCESS_FILE or "
                f"$HOME/.config/use-remote-windows/{DEFAULT_HOST_ACCESS_NAME})"
            ),
        )
        p.add_argument(
            "--use-saved-grant",
            action="store_true",
            help="Use a credential already saved by awesun-cli device grant",
        )

    preflight = subparsers.add_parser(
        "preflight",
        help="Check controller, target, device cache and credential readiness",
    )
    add_common(preflight)
    preflight.set_defaults(handler=cmd_preflight)

    prepare = subparsers.add_parser(
        "prepare",
        help="Open/reuse sessions, stage the Windows files, run Check and configure the tunnel",
    )
    add_common(prepare)
    prepare.set_defaults(handler=cmd_prepare)

    install = subparsers.add_parser(
        "install",
        help="Run bootstrap -Mode Install after explicit user approval and refresh state",
    )
    add_common(install)
    install.add_argument(
        "--user-approved-install",
        action="store_true",
        help="Required assertion that the user approved installing Windows-MCP",
    )
    install.add_argument(
        "--unattended",
        action="store_true",
        help="Pass -Unattended to bootstrap; only for a dedicated test machine",
    )
    install.add_argument(
        "--keep-telemetry",
        action="store_true",
        help="Pass -KeepTelemetry to bootstrap",
    )
    install.add_argument(
        "--install-timeout",
        type=float,
        default=600.0,
        help="Seconds to wait for the detached bootstrap Install worker",
    )
    install.set_defaults(handler=cmd_install)
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = _build_parser()
    args = parser.parse_args(argv)
    command = getattr(args, "command", None)
    try:
        payload = args.handler(args)
    except BootstrapError as exc:
        payload = {
            "ok": False,
            "command": command,
            "error": _bounded(str(exc)),
            "next_action": exc.next_action,
        }
        print(json.dumps(payload, ensure_ascii=False, indent=2))
        return 1
    except Exception as exc:  # noqa: BLE001 - top-level CLI boundary
        payload = {
            "ok": False,
            "command": command,
            "error": f"{type(exc).__name__}: {exc}",
        }
        print(json.dumps(payload, ensure_ascii=False, indent=2))
        return 1
    print(json.dumps(payload, ensure_ascii=False, indent=2))
    return 0 if payload.get("ok") else 1


if __name__ == "__main__":
    raise SystemExit(main())
