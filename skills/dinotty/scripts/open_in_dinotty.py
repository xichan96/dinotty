#!/usr/bin/env python3
"""Open a file in the user's Dinotty file viewer.

Usage:
    python3 open_in_dinotty.py <file>

The file must end up inside the workspace of the current Dinotty pane. Files
outside the workspace are copied to <workspace>/.claude/artifacts/ first.
"""

from __future__ import annotations

import json
import os
import shutil
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path
from typing import Optional

DEFAULT_URL = "http://127.0.0.1:8999"
ARTIFACT_DIR = ".claude/artifacts"


class Failure(Exception):
    """A user-facing failure with a short explanation."""


def http_json(
    url: str,
    method: str = "GET",
    token: Optional[str] = None,
    payload: Optional[dict] = None,
    timeout: float = 10.0,
) -> tuple[int, str]:
    data = None
    headers = {"Accept": "application/json"}
    if payload is not None:
        data = json.dumps(payload).encode("utf-8")
        headers["Content-Type"] = "application/json"
    if token:
        headers["Authorization"] = "Bearer " + token

    request = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            return response.status, response.read().decode("utf-8", "replace")
    except urllib.error.HTTPError as error:
        return error.code, error.read().decode("utf-8", "replace")
    except urllib.error.URLError as error:
        raise Failure("cannot reach Dinotty (" + url + "): " + str(error.reason)) from error


def token_from_file() -> Optional[str]:
    candidates = []
    xdg_data = os.environ.get("XDG_DATA_HOME", "").strip()
    if xdg_data:
        candidates.append(Path(xdg_data) / "dinotty" / "token")
    candidates.append(Path.home() / "Library/Application Support/dinotty/token")
    candidates.append(Path.home() / ".local/share/dinotty/token")
    appdata = os.environ.get("APPDATA", "").strip()
    if appdata:
        candidates.append(Path(appdata) / "dinotty" / "token")

    for candidate in candidates:
        try:
            value = candidate.read_text(encoding="utf-8").strip()
        except OSError:
            continue
        if value:
            return value
    return None


def get_token(base_url: str) -> str:
    env_token = os.environ.get("DINOTTY_TOKEN", "").strip()
    if env_token:
        return env_token

    status, body = http_json(base_url + "/api/auto-token")
    if status == 200:
        try:
            token = json.loads(body).get("token", "")
        except json.JSONDecodeError:
            token = ""
        if token:
            return token

    token = token_from_file()
    if token:
        return token

    raise Failure(
        "cannot get a Dinotty auth token: /api/auto-token is unavailable and no "
        "token file was found. Set DINOTTY_TOKEN explicitly."
    )


def get_pane_id() -> str:
    pane_id = os.environ.get("DINOTTY_PANE_ID", "").strip()
    if not pane_id:
        raise Failure(
            "DINOTTY_PANE_ID is not set. Run this script inside a Dinotty terminal "
            "tab, or set the environment variable explicitly."
        )
    return pane_id


def get_workspace_root(base_url: str, token: str, pane_id: str) -> Path:
    query = urllib.parse.urlencode({"pane_id": pane_id})
    status, body = http_json(base_url + "/api/workspace/cwd?" + query, token=token)
    if status != 200:
        raise Failure("cannot get the pane workspace (HTTP " + str(status) + "): " + body[:300])
    try:
        cwd = json.loads(body).get("cwd", "")
    except json.JSONDecodeError:
        cwd = ""
    if not cwd:
        raise Failure("the pane workspace is empty: " + body[:300])
    return Path(cwd).resolve()


def prepare_target(source: Path, workspace_root: Path) -> tuple[Path, bool]:
    """Return (path inside the workspace, copied?)."""
    resolved = source.resolve()
    try:
        resolved.relative_to(workspace_root)
        return resolved, False
    except ValueError:
        pass

    artifact_dir = workspace_root / ARTIFACT_DIR
    artifact_dir.mkdir(parents=True, exist_ok=True)
    destination = (artifact_dir / resolved.name).resolve()
    shutil.copy2(resolved, destination)
    return destination, True


ERROR_HINTS = {
    "NO_UI_CLIENT": "the user has not opened the Dinotty main UI, or the web client is disconnected; ask them to open Dinotty first.",
    "UNKNOWN_PANE": "DINOTTY_PANE_ID is stale (the tab may be closed); rerun inside the current Dinotty tab.",
    "CWD_UNAVAILABLE": "this pane has no usable workspace directory.",
    "OUTSIDE_WORKSPACE": "the file is outside this pane's workspace.",
    "PATH_NOT_FOUND": "the file does not exist or the path is unreadable.",
    "NOT_A_FILE": "the target is not a regular file.",
    "FILE_TOO_LARGE": "the file exceeds the viewer's size limit.",
    "SCOPE_DENIED": "the current token cannot read that path.",
}


def open_in_viewer(
    base_url: str, token: str, pane_id: str, relative_path: str
) -> dict:
    url = base_url + "/api/sessions/" + urllib.parse.quote(pane_id, safe="") + "/viewer"
    status, body = http_json(url, method="POST", token=token, payload={"path": relative_path})
    if status != 200:
        code = str(status)
        message = body[:300]
        try:
            error = json.loads(body).get("error") or {}
            code = str(error.get("code") or code)
            message = str(error.get("message") or message)
        except (json.JSONDecodeError, AttributeError):
            pass
        hint = ERROR_HINTS.get(code)
        raise Failure(code + ": " + message + (("; " + hint) if hint else ""))
    try:
        return json.loads(body)
    except json.JSONDecodeError as error:
        raise Failure("Dinotty returned an unparseable response: " + body[:300]) from error


def main(argv: list[str]) -> int:
    if len(argv) != 2 or argv[1] in {"-h", "--help"}:
        print("usage: open_in_dinotty.py <file>", file=sys.stderr)
        return 2

    source = Path(argv[1]).expanduser()
    if not source.is_file():
        raise Failure("file does not exist: " + str(source))

    base_url = os.environ.get("DINOTTY_URL", DEFAULT_URL).rstrip("/")
    pane_id = get_pane_id()
    token = get_token(base_url)
    workspace_root = get_workspace_root(base_url, token, pane_id)

    target, copied = prepare_target(source, workspace_root)
    relative_path = target.relative_to(workspace_root).as_posix()

    result = open_in_viewer(base_url, token, pane_id, relative_path)

    print("Opened in Dinotty: " + relative_path)
    if copied:
        print("(the source was outside the workspace and was copied to " + ARTIFACT_DIR + "/)")
    print(
        "request_id="
        + str(result.get("request_id", ""))
        + " delivered_clients="
        + str(result.get("delivered_clients", ""))
    )
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv))
    except Failure as failure:
        print("error: " + str(failure), file=sys.stderr)
        sys.exit(1)