# SPDX-License-Identifier: AGPL-3.0-only
"""The community package inside a real Synapse 1.167.0, on SQLite, on one server.

Starts a homeserver in a subprocess with ``UsirModule`` and the development login
module, creates a community over HTTP and drives it with plain Matrix requests, the way
the app will: the reconciler must build the channels, follow joins, apply a mute, and
layer 1 must refuse what the rules refuse, with the codes of contracts/errors/.
Federation is covered by the two-server tests of the dev environment.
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
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import pytest

pytestmark = pytest.mark.integration

MODULES_ROOT = Path(__file__).resolve().parents[2]
SERVER_NAME = "hs1.usir.test"
SERVICE = f"@usir-service:{SERVER_NAME}"
NS = "org.usir"
WAIT_S = 30


@dataclass
class Synapse:
    base: str
    log: Path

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
        "rc_login": {"address": loose, "account": loose},
        "rc_message": loose,
        # Each account may join three rooms at once by itself; the joins and invites
        # the reconciler makes must not count (rc_invites keeps Synapse's defaults).
        "rc_joins": {"local": {"per_second": 0.01, "burst_count": 3}, "remote": loose},
        "rc_joins_per_room": loose,
        "modules": [
            {"module": "usir_synapse_dev.DevLoginModule", "config": {}},
            {"module": "usir_synapse.UsirModule", "config": {"admin_api_base_url": base_url}},
        ],
    }
    path = directory / "homeserver.yaml"
    path.write_text(json.dumps(config))  # JSON is YAML
    return path


@pytest.fixture(scope="module")
def synapse(tmp_path_factory: pytest.TempPathFactory) -> Iterator[Synapse]:
    directory = tmp_path_factory.mktemp("synapse-community")
    port = free_port()
    config = write_config(directory, port)
    env = dict(os.environ, PYTHONPATH=str(MODULES_ROOT))
    output = open(directory / "stdout.txt", "w")  # noqa: SIM115
    process = subprocess.Popen(  # noqa: S603
        [sys.executable, "-m", "synapse.app.homeserver", "-c", str(config)],
        cwd=directory,
        env=env,
        stdout=output,
        stderr=subprocess.STDOUT,
    )
    srv = Synapse(f"http://127.0.0.1:{port}", directory / "homeserver.log")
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


def test_a_new_community_has_its_space_and_three_channels(synapse: Synapse) -> None:
    owner = login(synapse, "founder")
    space_id, channels = create(owner, description="每周读一本书")
    assert set(channels) == {"general", "announcements", "files"}
    space = owner.state(space_id)
    assert space[("m.room.create", "")]["sender"] == SERVICE
    assert space[("m.room.create", "")]["content"]["type"] == "m.space"
    assert space[("m.room.join_rules", "")]["content"]["join_rule"] == "public"
    assert space[("m.room.member", owner.user_id)]["content"]["membership"] == "join"
    power = space[("m.room.power_levels", "")]["content"]
    assert power["users"] == {owner.user_id: 90}
    assert space[(f"{NS}.community", "")]["content"]["owner"] == owner.user_id
    for key, room_id in channels.items():
        assert ("m.space.child", room_id) in space
        channel = wait_for(
            f"the founder in {key}",
            lambda room_id=room_id: (
                owner.state(room_id) if room_id in owner.joined_rooms() else None
            ),
        )
        assert channel[("m.room.create", "")]["sender"] == SERVICE
        assert channel[(f"{NS}.channel", "")]["content"]["key"] == key
        assert channel[("m.space.parent", space_id)]["content"]["canonical"] is True
        rule = channel[("m.room.join_rules", "")]["content"]
        assert rule["join_rule"] == "restricted"
        assert rule["allow"] == [{"type": "m.room_membership", "room_id": space_id}]
        assert ("m.room.encryption", "") not in channel  # open communities are not encrypted
    general = owner.state(channels["general"])
    assert general[("m.room.retention", "")]["content"] == {"max_lifetime": 90 * 86_400_000}
    assert ("m.room.retention", "") not in owner.state(channels["announcements"])


def test_members_follow_the_space_and_a_mute_silences_them(synapse: Synapse) -> None:
    owner = login(synapse, "host")
    space_id, channels = create(owner)
    reader = login(synapse, "reader")
    status, body = reader.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})
    assert status == 200, body
    wait_for(
        "the reader in every channel",
        lambda: True if set(channels.values()) <= reader.joined_rooms() else None,
    )
    status, body = reader.send_text(channels["general"], "大家好")
    assert status == 200, body
    status, body = reader.send_text(channels["announcements"], "我也想发公告")
    assert status == 403, body

    until = int(time.time() * 1000) + 3_600_000
    mute_key = reader.user_id.removeprefix("@")
    status, body = owner.put_state(
        space_id, f"{NS}.community.mute", mute_key, {"v": 1, "until_ts": until}
    )
    assert status == 200, body

    def muted() -> bool | None:
        power = owner.state(channels["general"])[("m.room.power_levels", "")]["content"]
        return True if power["users"].get(reader.user_id) == -1 else None

    wait_for("the mute in general", muted)
    status, body = reader.send_text(channels["general"], "还能说话吗")
    assert status == 403, body

    # Leaving the space takes the reader out of every channel.
    status, body = reader.call("POST", f"/_matrix/client/v3/rooms/{q(space_id)}/leave", {})
    assert status == 200, body
    wait_for(
        "the reader out of every channel",
        lambda: True if not set(channels.values()) & reader.joined_rooms() else None,
    )


def test_the_reconcilers_joins_and_invites_are_not_rate_limited(synapse: Synapse) -> None:
    # By approval: the service account invites the owner into the space.
    owner = login(synapse, "warden")
    space_id, channels = create(owner, join_mode="approval")
    space = owner.state(space_id)
    assert space[("m.room.join_rules", "")]["content"]["join_rule"] == "knock"
    assert space[("m.room.member", owner.user_id)]["content"]["membership"] == "join"
    wait_for(
        "the owner in every channel",
        lambda: True if set(channels.values()) <= owner.joined_rooms() else None,
    )
    assert all(("m.room.encryption", "") in owner.state(r) for r in channels.values())

    # Open, eight channels: a new member is joined to all eight at once.
    host = login(synapse, "curator")
    space_id, _ = create(host)
    listing = host.state(space_id)[(f"{NS}.community.channels", "")]["content"]
    extra = [
        {"key": f"room{i}", "name": f"分组{i}", "kind": "chat", "order": 3 + i} for i in range(5)
    ]
    status, body = host.put_state(
        space_id,
        f"{NS}.community.channels",
        "",
        {**listing, "v": 1, "channels": [*listing["channels"], *extra]},
    )
    assert status == 200, body

    def eight() -> dict[str, str] | None:
        found = (status_of(host, space_id) or {}).get("channels", {})
        return dict(found) if len(found) == 8 else None

    rooms = wait_for("eight channels", eight)
    guest = login(synapse, "guest")
    status, body = guest.call("POST", f"/_matrix/client/v3/join/{q(space_id)}", {})
    assert status == 200, body
    wait_for(
        "the guest in all eight",
        lambda: True if set(rooms.values()) <= guest.joined_rooms() else None,
        timeout_s=10,
    )


def test_layer_one_refuses_with_the_contract_codes(synapse: Synapse) -> None:
    owner = login(synapse, "keeper")
    space_id, channels = create(owner)
    settings = owner.state(space_id)[(f"{NS}.community", "")]["content"]

    status, body = owner.put_state(
        space_id, f"{NS}.community", "", {**settings, "retention_days": 3}
    )
    assert status == 403, body
    assert body["errcode"] == "USIR_COMMUNITY_LIMIT_EXCEEDED"
    assert body["limit"] == "retention_days"
    assert body["max"] == 365

    status, body = owner.put_state(space_id, f"{NS}.community.roles", "", {"v": 1})
    assert status == 403, body
    assert body["errcode"] == "USIR_COMMUNITY_INVALID_STATE"

    status, body = owner.call("POST", f"/_matrix/client/v3/rooms/{q(space_id)}/leave", {})
    assert status == 403, body
    assert body["errcode"] == "USIR_COMMUNITY_UNSUPPORTED_CHANGE"
    assert space_id in owner.joined_rooms()

    # Channel rooms belong to the service account: the owner changes them via the space.
    general = channels["general"]
    wait_for("the owner in general", lambda: True if general in owner.joined_rooms() else None)
    power = owner.state(general)[("m.room.power_levels", "")]["content"]
    status, body = owner.put_state(general, "m.room.power_levels", "", {**power, "users": {}})
    assert status == 403, body
    status, body = owner.put_state(general, "m.room.name", "", {"name": "改名"})
    assert status == 403, body


def test_server_info_names_the_community_limits(synapse: Synapse) -> None:
    status, info = synapse.request("GET", "/_usir/client/v1/server_info")
    assert status == 200, info
    assert info["limits"]["owned_communities"] == 10
    assert info["limits"]["channels"] == 30
    assert info["retention"] == {
        "community_days_default": 90,
        "community_days_min": 7,
        "community_days_max": 365,
    }


def test_the_log_holds_no_message_text_and_no_module_errors(synapse: Synapse) -> None:
    text = synapse.log.read_text(encoding="utf-8", errors="replace")
    assert "大家好" not in text
    assert "还能说话吗" not in text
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
    assert not errors, errors
