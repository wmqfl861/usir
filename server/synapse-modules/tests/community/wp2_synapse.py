# SPDX-License-Identifier: AGPL-3.0-only
"""A real Synapse 1.167 in a subprocess, on SQLite, for WP2's single-server tests.

``running(directory, tunables=..., resources=...)`` starts a homeserver with
``UsirModule`` (every sub-package) and the development login module, and stops it
afterwards. Federation is covered by the two-server tests of the dev environment.
"""

from __future__ import annotations

import json
import os
import socket
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path
from typing import Any

HERE = Path(__file__).resolve().parent
MODULES_ROOT = HERE.parents[1]
SERVER_NAME = "hs1.usir.test"
SERVICE = f"@usir-service:{SERVER_NAME}"
NS = "org.usir"
WAIT_S = 30


@dataclass
class Synapse:
    base: str
    log: Path

    @property
    def database(self) -> Path:
        return self.log.parent / "homeserver.db"

    def request(
        self, method: str, path: str, body: Any = None, *, token: str | None = None
    ) -> tuple[int, Any]:
        data = None if body is None else json.dumps(body).encode()
        headers = {"Content-Type": "application/json"} if body is not None else {}
        if token:
            headers["Authorization"] = f"Bearer {token}"
        request = urllib.request.Request(  # noqa: S310 - always http://127.0.0.1
            self.base + path, data=data, method=method, headers=headers
        )
        try:
            with urllib.request.urlopen(request, timeout=30) as response:  # noqa: S310
                return response.status, json.loads(response.read() or b"{}")
        except urllib.error.HTTPError as e:
            return e.code, json.loads(e.read() or b"{}")

    def raw(self, method: str, path: str, data: bytes | None, *, token: str) -> tuple[int, bytes]:
        """A request with a body that is not JSON (an upload); the answer's bytes."""
        headers = {"Authorization": f"Bearer {token}"}
        if data is not None:
            headers["Content-Type"] = "application/octet-stream"
        request = urllib.request.Request(  # noqa: S310 - always http://127.0.0.1
            self.base + path, data=data, method=method, headers=headers
        )
        try:
            with urllib.request.urlopen(request, timeout=30) as response:  # noqa: S310
                return response.status, response.read()
        except urllib.error.HTTPError as e:
            return e.code, e.read()


@dataclass
class User:
    synapse: Synapse
    user_id: str
    token: str
    _txn: int = 0

    def call(self, method: str, path: str, body: Any = None) -> tuple[int, Any]:
        return self.synapse.request(method, path, body, token=self.token)

    def state(self, room_id: str) -> dict[tuple[str, str], dict[str, Any]]:
        status, events = self.call("GET", f"/_matrix/client/v3/rooms/{q(room_id)}/state")
        assert status == 200, events
        return {(e["type"], e["state_key"]): e for e in events}

    def put_state(
        self, room_id: str, event_type: str, state_key: str, content: dict[str, Any]
    ) -> tuple[int, Any]:
        path = f"/_matrix/client/v3/rooms/{q(room_id)}/state/{q(event_type)}/{q(state_key)}"
        return self.call("PUT", path, content)

    def send_text(self, room_id: str, text: str) -> tuple[int, Any]:
        self._txn += 1
        path = f"/_matrix/client/v3/rooms/{q(room_id)}/send/m.room.message/t{self._txn}"
        return self.call("PUT", path, {"msgtype": "m.text", "body": text})

    def joined_rooms(self) -> set[str]:
        status, body = self.call("GET", "/_matrix/client/v3/joined_rooms")
        assert status == 200, body
        return set(body["joined_rooms"])


def q(value: str) -> str:
    return urllib.parse.quote(value, safe="")


#: Whoever asks the system for a free port is given none of these.
_held: list[socket.socket] = []


def free_port() -> int:
    """One that stays free for a server of this test, also while that is off: the tests next to
    this one start servers, too. It is bound here, and nobody listens; so a server still can."""
    s = socket.socket()
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    s.bind(("127.0.0.1", 0))
    _held.append(s)
    return int(s.getsockname()[1])


def write_config(
    directory: Path,
    port: int,
    *,
    tunables: dict[str, Any] | None = None,
    resources: tuple[str, ...] = ("client",),
    probes: tuple[str, ...] = (),
) -> Path:
    from signedjson.key import generate_signing_key, write_signing_keys

    if not (directory / "signing.key").exists():  # the first start of this server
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
        "root": {"level": "INFO", "handlers": ["file"]},
        "loggers": {"usir_synapse": {"level": "DEBUG"}},
        "disable_existing_loggers": False,
    }
    (directory / "log.config").write_text(json.dumps(log_config))
    base_url = f"http://127.0.0.1:{port}"
    loose = {"per_second": 1000, "burst_count": 1000}
    config = {
        "server_name": SERVER_NAME,
        "public_baseurl": base_url + "/",
        "pid_file": str(directory / "homeserver.pid"),
        "listeners": [
            {
                "port": port,
                "bind_addresses": ["127.0.0.1"],
                "type": "http",
                "tls": False,
                "x_forwarded": False,
                "resources": [{"names": list(resources), "compress": False}],
            }
        ],
        "database": {"name": "sqlite3", "args": {"database": str(directory / "homeserver.db")}},
        "media_store_path": str(directory / "media"),
        "signing_key_path": str(directory / "signing.key"),
        "log_config": str(directory / "log.config"),
        "report_stats": False,
        # What Synapse makes up for once in a new database is over at once, instead of within a
        # minute. A room deleted meanwhile can get in its way.
        "background_updates": {"sleep_enabled": False},
        "trusted_key_servers": [],
        "suppress_key_server_warning": True,
        "enable_registration": False,
        "rc_login": {"address": loose, "account": loose},
        "rc_message": loose,
        # Each account may join three rooms at once by itself; the joins and invites
        # the reconciler makes must not count (rc_invites keeps Synapse's defaults).
        "rc_joins": {"local": {"per_second": 0.01, "burst_count": 3}, "remote": loose},
        "rc_joins_per_room": loose,
        "modules": [
            {"module": "usir_synapse_dev.DevLoginModule", "config": {}},
            {
                "module": "usir_synapse.UsirModule",
                "config": {"admin_api_base_url": base_url, "tunables": tunables or {}},
            },
            *({"module": probe, "config": {}} for probe in probes),
        ],
    }
    path = directory / "homeserver.yaml"
    path.write_text(json.dumps(config))  # JSON is YAML
    return path


def start(directory: Path, config: Path, srv: Synapse) -> subprocess.Popen[bytes]:
    """Synapse, once it answers."""
    said = directory / "stdout.txt"
    with open(said, "w") as output:
        process = subprocess.Popen(  # noqa: S603
            [sys.executable, "-m", "synapse.app.homeserver", "-c", str(config)],
            cwd=directory,
            env=dict(os.environ, PYTHONPATH=os.pathsep.join([str(MODULES_ROOT), str(HERE)])),
            stdout=output,
            stderr=subprocess.STDOUT,
        )
    deadline = time.monotonic() + 90
    while True:
        if process.poll() is not None:
            raise RuntimeError("Synapse exited:\n" + said.read_text()[-4000:])
        try:
            with urllib.request.urlopen(srv.base + "/health", timeout=2):  # noqa: S310
                return process
        except OSError:
            if time.monotonic() > deadline:
                process.kill()
                raise RuntimeError("Synapse did not come up") from None
            time.sleep(0.25)


@contextmanager
def running(
    directory: Path,
    *,
    tunables: dict[str, Any] | None = None,
    resources: tuple[str, ...] = ("client",),
    probes: tuple[str, ...] = (),
) -> Iterator[Synapse]:
    """Synapse with this module configuration, until the block ends. In a directory where it
    ran before it goes on with what it had. ``probes`` are more modules, of this directory."""
    port = free_port()
    config = write_config(directory, port, tunables=tunables, resources=resources, probes=probes)
    srv = Synapse(f"http://127.0.0.1:{port}", directory / "homeserver.log")
    process = start(directory, config, srv)
    try:
        yield srv
    finally:
        process.terminate()
        try:
            process.wait(timeout=20)
        except subprocess.TimeoutExpired:
            process.kill()


def module_errors(synapse: Synapse) -> list[str]:
    """ERROR and CRITICAL lines of usir_synapse in the log."""
    text = synapse.log.read_text(encoding="utf-8", errors="replace")
    errors = []
    for line in text.splitlines():
        # "%(asctime)s %(name)s %(levelname)s %(message)s"; asctime holds one space.
        fields = line.split(" ", 4)
        if (
            len(fields) > 3
            and fields[2].startswith("usir_synapse")
            and fields[3] in ("ERROR", "CRITICAL")
        ):
            errors.append(line)
    return errors


def login(synapse: Synapse, localpart: str) -> User:
    status, body = synapse.request(
        "POST", "/_usir/client/v1/auth/dev/login", {"localpart": localpart}
    )
    assert status == 200, body
    status, answer = synapse.request(
        "POST", "/_matrix/client/v3/login", {"type": "m.login.token", "token": body["login_token"]}
    )
    assert status == 200, answer
    return User(synapse, answer["user_id"], answer["access_token"])


def wait_for[T](what: str, probe: Callable[[], T | None], timeout_s: float = WAIT_S) -> T:
    deadline = time.monotonic() + timeout_s
    while True:
        value = probe()
        if value is not None:
            return value
        if time.monotonic() > deadline:
            raise AssertionError(f"timed out waiting for {what}")
        time.sleep(0.2)


def status_of(owner: User, space_id: str) -> dict[str, Any] | None:
    event = owner.state(space_id).get((f"{NS}.community.status", ""))
    return None if event is None else dict(event["content"])


def create(owner: User, **fields: Any) -> tuple[str, dict[str, str]]:
    """Create a community; wait until the reconciler reports its three channels."""
    body = {"v": 1, "name": "读书会", "join_mode": "open", **fields}
    status, answer = owner.call("POST", "/_usir/client/v1/communities", body)
    assert status == 200, answer
    assert answer["server_name"] == SERVER_NAME
    space_id = str(answer["space_id"])

    def channels() -> dict[str, str] | None:
        status = status_of(owner, space_id)
        if status is None or len(status.get("channels", {})) < 3:
            return None
        return dict(status["channels"])

    return space_id, wait_for("the default channels", channels)
