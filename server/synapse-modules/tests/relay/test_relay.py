# SPDX-License-Identifier: AGPL-3.0-only
"""Relay credentials: coturn's TURN REST convention, daily labels, server_info."""

from __future__ import annotations

import base64
import hashlib
import hmac
from pathlib import Path
from typing import Any

import pytest
from synapse.module_api.errors import SynapseError

from tests import contracts
from tests.auth.harness import errcode
from usir_synapse import UsirModule
from usir_synapse.common import constants
from usir_synapse.common.errors import UsirError
from usir_synapse.common.router import Group
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeRequest, resolve
from usir_synapse.common.usage import refuse
from usir_synapse.relay.service import (
    CREDENTIALS_LIMIT,
    DAY_MS,
    KEEP_DAYS,
    RelayService,
    parse_config,
    turn_password,
)

SECRET = "relay-test-secret-0123456789"
URIS = [
    "turn:turn.hs1.usir.test:3478?transport=udp",
    "turn:turn.hs1.usir.test:3478?transport=tcp",
    "turns:turn.hs1.usir.test:443?transport=tcp",
]
RELAY = {"turn_shared_secret": SECRET, "uris": URIS}


class Server:
    def __init__(self, relay: dict[str, Any] | None = None, **tunables: Any) -> None:
        self.api = FakeModuleApi()
        config: dict[str, Any] = {
            "subpackages": ["relay"],
            "relay": RELAY if relay is None else relay,
        }
        if tunables:
            config["tunables"] = {f"relay.{k}": v for k, v in tunables.items()}
        self.module = UsirModule(
            UsirModule.parse_config(config), self.api, http=FakeAdminApi(self.api)
        )  # type: ignore[arg-type]
        assert resolve(self.module.started) is True

    @property
    def relay(self) -> RelayService:
        part = self.module.part("relay")
        assert isinstance(part, RelayService)
        return part

    def get(self, path: str, token: str | None = None) -> dict[str, Any]:
        request = FakeRequest("GET", constants.HTTP_CLIENT_V1 + path, access_token=token)
        status, body = contracts.dispatch(self.module.ctx.router, Group.CLIENT, request)
        assert status == 200, body
        return body

    def fails(self, path: str, token: str | None = None) -> SynapseError:
        with pytest.raises(SynapseError) as raised:
            self.get(path, token)
        return raised.value

    def labels(self) -> list[tuple[Any, ...]]:
        return self.api.db.query("SELECT day, user_id, label FROM usir_relay_labels ORDER BY day")


def label_of(credentials: dict[str, Any]) -> str:
    return str(credentials["username"].split(":", 1)[1])


def test_credentials_follow_the_turn_rest_convention() -> None:
    server = Server()
    token = server.api.login("alice")
    now = server.api.clock.now_ms
    body = server.get("/relay/credentials", token)
    expiry, label = body["username"].split(":")
    assert int(expiry) == (now + 3_600_000) // 1000
    expected = hmac.new(SECRET.encode(), body["username"].encode(), hashlib.sha1).digest()
    assert (
        body["password"]
        == base64.b64encode(expected).decode()
        == turn_password(SECRET.encode(), body["username"])
    )
    assert body["uris"] == URIS
    assert body["max_file_bytes"] == 200 * 1024 * 1024
    assert 3_599_000 < body["ttl_ms"] <= 3_600_000
    assert int(expiry) * 1000 == now + body["ttl_ms"]
    # The label says nothing about the account.
    assert "alice" not in label and len(label) == 22


def test_one_label_per_account_and_day() -> None:
    server = Server()
    alice, bob = server.api.login("alice"), server.api.login("bob")
    first = label_of(server.get("/relay/credentials", alice))
    assert label_of(server.get("/relay/credentials", alice)) == first
    assert label_of(server.get("/relay/credentials", bob)) != first
    server.api.clock.advance(DAY_MS)
    second = label_of(server.get("/relay/credentials", alice))
    assert second != first
    day = server.api.clock.now_ms // DAY_MS
    assert [row for row in server.labels() if row[1] == "@alice:hs1.usir.test"] == [
        (day - 1, "@alice:hs1.usir.test", first),
        (day, "@alice:hs1.usir.test", second),
    ]


def test_old_labels_are_swept() -> None:
    server = Server()
    token = server.api.login("alice")
    server.get("/relay/credentials", token)
    server.api.clock.advance((KEEP_DAYS - 1) * DAY_MS)
    assert resolve(server.relay.sweep()) == 0
    server.api.clock.advance(DAY_MS)
    assert resolve(server.relay.sweep()) == 1
    assert server.labels() == []


def test_server_info_and_tunables() -> None:
    server = Server(credential_ttl_minutes=10, max_file_mib=50)
    info = server.get("/server_info")
    assert info["relay"] == {"available": True, "max_file_bytes": 50 * 1024 * 1024}
    body = server.get("/relay/credentials", server.api.login("alice"))
    assert 599_000 < body["ttl_ms"] <= 600_000
    assert body["max_file_bytes"] == 50 * 1024 * 1024


def test_a_server_without_a_relay() -> None:
    server = Server(relay={})
    assert server.get("/server_info")["relay"] == {"available": False}
    error = server.fails("/relay/credentials", server.api.login("alice"))
    assert (error.code, errcode(error)) == (404, "USIR_RELAY_UNAVAILABLE")


def test_credentials_need_a_login() -> None:
    server = Server()
    error = server.fails("/relay/credentials")
    assert (error.code, errcode(error)) == (401, "M_MISSING_TOKEN")
    assert server.labels() == []


def test_credentials_are_rate_limited_per_account() -> None:
    server = Server()
    alice, bob = server.api.login("alice"), server.api.login("bob")
    for _ in range(CREDENTIALS_LIMIT.burst):
        server.get("/relay/credentials", alice)
    error = server.fails("/relay/credentials", alice)
    assert (error.code, errcode(error)) == (429, "M_LIMIT_EXCEEDED")
    server.get("/relay/credentials", bob)


def test_the_usage_check_can_refuse() -> None:
    server = Server()

    class NoRelay:
        async def check(self, user_id: str, action: str, params: dict[str, Any]) -> None:
            if action == "relay.credentials":
                refuse(action)

    server.module.ctx.usage.install(NoRelay(), owner="test")
    error = server.fails("/relay/credentials", server.api.login("alice"))
    assert isinstance(error, UsirError)
    assert (error.code, errcode(error)) == (403, "USIR_USAGE_LIMIT_EXCEEDED")


def test_the_secret_can_come_from_a_file(tmp_path: Path) -> None:
    path = tmp_path / "turn_secret"
    path.write_text(SECRET + "\n")
    config = parse_config({"turn_shared_secret_path": str(path), "uris": URIS[:1]})
    assert config.secret == SECRET.encode() and config.uris == tuple(URIS[:1])
    assert SECRET not in repr(config)


@pytest.mark.parametrize(
    ("raw", "message"),
    [
        ({"turn_shared_secret": SECRET}, "both"),
        ({"uris": URIS}, "both"),
        ({"turn_shared_secret": "short", "uris": URIS}, "at least 16"),
        ({"turn_shared_secret": SECRET, "uris": []}, "relay.uris"),
        ({"turn_shared_secret": SECRET, "uris": ["https://turn.example.org"]}, "relay.uris"),
        ({"turn_shared_secret": SECRET, "uris": ["turn:x:3478?transport=sctp"]}, "relay.uris"),
        ({"turn_shared_secret": SECRET, "uris": ["turn: x"]}, "relay.uris"),
        ({"turn_shared_secret": SECRET, "uris": [URIS[0] + "\n"]}, "relay.uris"),
        ({"turn_shared_secret": SECRET, "uris": URIS * 4}, "relay.uris"),
        ({"turn_shared_secret": SECRET, "turn_shared_secret_path": "/x", "uris": URIS}, "not both"),
        ({"turn_shared_secret_path": "/nonexistent/turn_secret", "uris": URIS}, "cannot be read"),
        ({"secret": SECRET}, "unknown options"),
    ],
)
def test_config_errors(raw: dict[str, Any], message: str) -> None:
    with pytest.raises(ValueError, match=message):
        parse_config(raw)
