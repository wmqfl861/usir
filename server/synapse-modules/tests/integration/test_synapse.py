# SPDX-License-Identifier: AGPL-3.0-only
"""usir_synapse inside a real Synapse 1.167.0, on SQLite.

Starts a homeserver in a subprocess with ``UsirModule``, the development login module
and ``probe_module.ProbeModule``, then talks HTTP to it. Takes about ten seconds;
``python -m pytest -m "not integration"`` skips it.
"""

from __future__ import annotations

import json
import os
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.request
from collections.abc import Iterator
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import pytest

pytestmark = pytest.mark.integration

MODULES_ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
SECRET = "+64210000000"


@dataclass
class Server:
    base: str
    log: Path

    def request(
        self,
        method: str,
        path: str,
        body: Any = None,
        *,
        raw: bytes | None = None,
        headers: dict[str, str] | None = None,
        token: str | None = None,
    ) -> tuple[int, dict[str, Any], Any]:
        data = raw if raw is not None else (None if body is None else json.dumps(body).encode())
        all_headers = dict(headers or {})
        if body is not None:
            all_headers.setdefault("Content-Type", "application/json")
        if token:
            all_headers["Authorization"] = f"Bearer {token}"
        request = urllib.request.Request(  # noqa: S310 - always http://127.0.0.1
            self.base + path, data=data, method=method, headers=all_headers
        )
        try:
            with urllib.request.urlopen(request, timeout=30) as response:  # noqa: S310
                return response.status, dict(response.headers), json.loads(response.read() or b"{}")
        except urllib.error.HTTPError as e:
            return e.code, dict(e.headers), json.loads(e.read() or b"{}")


def free_port() -> int:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


def write_config(directory: Path, port: int) -> Path:
    from signedjson.key import generate_signing_key, write_signing_keys

    with open(directory / "signing.key", "w") as fh:
        write_signing_keys(fh, [generate_signing_key("test")])
    log_config = {
        "version": 1,
        "formatters": {"plain": {"format": "%(asctime)s %(name)s %(levelname)s %(message)s"}},
        "handlers": {
            "file": {
                "class": "logging.FileHandler",
                "filename": str(directory / "homeserver.log"),
                "formatter": "plain",
            }
        },
        "root": {"level": "DEBUG", "handlers": ["file"]},
        "loggers": {"synapse.storage.SQL": {"level": "INFO"}},
        "disable_existing_loggers": False,
    }
    (directory / "log.config").write_text(json.dumps(log_config))
    base_url = f"http://127.0.0.1:{port}"
    config = {
        "server_name": "hs1.usir.test",
        "public_baseurl": base_url + "/",
        "pid_file": str(directory / "homeserver.pid"),
        "listeners": [
            {
                "port": port,
                "bind_addresses": ["127.0.0.1"],
                "type": "http",
                "tls": False,
                "x_forwarded": False,
                "resources": [{"names": ["client"], "compress": False}],
            }
        ],
        "database": {"name": "sqlite3", "args": {"database": str(directory / "homeserver.db")}},
        "media_store_path": str(directory / "media"),
        "signing_key_path": str(directory / "signing.key"),
        "log_config": str(directory / "log.config"),
        "report_stats": False,
        "trusted_key_servers": [],
        "suppress_key_server_warning": True,
        "enable_registration": False,
        "rc_login": {
            "address": {"per_second": 1000, "burst_count": 1000},
            "account": {"per_second": 1000, "burst_count": 1000},
        },
        "modules": [
            {"module": "usir_synapse_dev.DevLoginModule", "config": {}},
            {"module": "usir_synapse.UsirModule", "config": {"admin_api_base_url": base_url}},
            {
                "module": "probe_module.ProbeModule",
                "config": {"service_localpart": "usir-service", "admin_api_base_url": base_url},
            },
        ],
    }
    path = directory / "homeserver.yaml"
    path.write_text(json.dumps(config))  # JSON is YAML
    return path


@pytest.fixture(scope="module")
def server(tmp_path_factory: pytest.TempPathFactory) -> Iterator[Server]:
    directory = tmp_path_factory.mktemp("synapse")
    port = free_port()
    config = write_config(directory, port)
    env = dict(os.environ, PYTHONPATH=os.pathsep.join([str(MODULES_ROOT), str(HERE)]))
    output = open(directory / "stdout.txt", "w")  # noqa: SIM115
    process = subprocess.Popen(  # noqa: S603
        [sys.executable, "-m", "synapse.app.homeserver", "-c", str(config)],
        cwd=directory,
        env=env,
        stdout=output,
        stderr=subprocess.STDOUT,
    )
    srv = Server(f"http://127.0.0.1:{port}", directory / "homeserver.log")
    try:
        deadline = time.monotonic() + 90
        while True:
            if process.poll() is not None:
                raise RuntimeError(
                    "Synapse exited:\n" + (directory / "stdout.txt").read_text()[-4000:]
                )
            try:
                with urllib.request.urlopen(srv.base + "/health", timeout=2):  # noqa: S310
                    break
            except OSError:
                if time.monotonic() > deadline:
                    raise RuntimeError("Synapse did not come up") from None
                time.sleep(0.25)
        yield srv
    finally:
        process.terminate()
        try:
            process.wait(timeout=20)
        except subprocess.TimeoutExpired:
            process.kill()
        output.close()


def dev_login(server: Server, localpart: str) -> str:
    """Development login, then the standard Matrix token login; returns an access token."""
    status, _, body = server.request(
        "POST", "/_usir/client/v1/auth/dev/login", {"localpart": localpart}
    )
    assert status == 200, body
    status, _, login = server.request(
        "POST", "/_matrix/client/v3/login", {"type": "m.login.token", "token": body["login_token"]}
    )
    assert status == 200, login
    assert login["user_id"] == f"@{localpart}:hs1.usir.test"
    return str(login["access_token"])


def test_dev_login_and_user_routes(server: Server) -> None:
    token = dev_login(server, "alice")
    status, _, body = server.request("GET", "/_usir/client/v1/probe/whoami", token=token)
    assert status == 200 and body["user_id"] == "@alice:hs1.usir.test" and body["device_id"]
    status, _, body = server.request("GET", "/_usir/client/v1/probe/whoami")
    assert (status, body["errcode"]) == (401, "M_MISSING_TOKEN")
    status, _, body = server.request("GET", "/_usir/client/v1/probe/whoami", token="nope")
    assert (status, body["errcode"]) == (401, "M_UNKNOWN_TOKEN")


def test_unknown_routes(server: Server) -> None:
    for path in ("/_usir/client/v1/nothing", "/_usir/public/v1", "/_usir/admin/v1/x/y"):
        status, _, body = server.request("GET", path)
        assert (status, body["errcode"]) == (404, "M_UNRECOGNIZED"), path
    status, _, body = server.request("GET", "/_usir/client/v1/auth/dev/login")
    assert (status, body["errcode"]) == (405, "M_UNRECOGNIZED")


def test_admin_session_and_its_checks(server: Server) -> None:
    path = "/_usir/admin/v1/probe/echo"
    status, _, body = server.request("POST", path, {"a": 1})
    assert (status, body["errcode"]) == (401, "USIR_ADMIN_SESSION_REQUIRED")
    cookie = {"Cookie": "usir_admin_session=probe-session"}
    status, _, body = server.request("POST", path, {"a": 1}, headers=cookie)
    assert status == 200 and body == {"actor": "probe-operator", "body": {"a": 1}}
    status, _, body = server.request(
        "POST", path, {"a": 1}, headers={**cookie, "Origin": "https://evil.example"}
    )
    assert (status, body["errcode"]) == (403, "M_FORBIDDEN")
    status, _, body = server.request(
        "POST", path, raw=b"a=1", headers={**cookie, "Content-Type": "text/plain"}
    )
    assert (status, body["errcode"]) == (415, "M_NOT_JSON")
    bad = {"Cookie": "usir_admin_session=other"}
    status, _, body = server.request("POST", path, {"a": 1}, headers=bad)
    assert (status, body["errcode"]) == (401, "USIR_ADMIN_SESSION_INVALID")


def test_rate_limit_by_address(server: Server) -> None:
    results = [server.request("GET", "/_usir/public/v1/probe/limited") for _ in range(3)]
    assert [status for status, _, _ in results] == [200, 200, 429]
    _, headers, body = results[2]
    assert body["errcode"] == "M_LIMIT_EXCEEDED" and body["retry_after_ms"] > 0
    assert int(headers["Retry-After"]) >= 1


def test_admin_api_as_the_service_account(server: Server) -> None:
    token = dev_login(server, "bob")
    _, _, me = server.request("GET", "/_usir/client/v1/probe/whoami", token=token)
    status, _, body = server.request("GET", "/_usir/client/v1/probe/admin_api", token=token)
    assert status == 200, body
    assert me["device_id"] in body["devices"]
    assert body["destination"] is None  # never talked to hs2
    assert body["missing"] == 404


def test_bodies_stay_out_of_the_log(server: Server) -> None:
    raw = b'{"localpart": "' + SECRET.encode() + b'", '
    status, _, body = server.request(
        "POST",
        "/_usir/client/v1/auth/dev/login",
        raw=raw,
        headers={"Content-Type": "application/json"},
    )
    assert (status, body["errcode"]) == (400, "M_NOT_JSON")
    time.sleep(0.2)
    log = server.log.read_text()
    assert "usir_synapse started" in log
    assert SECRET not in log
    for token_line in (line for line in log.splitlines() if "access token" in line.lower()):
        assert "syt_" not in token_line
