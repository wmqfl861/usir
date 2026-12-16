# SPDX-License-Identifier: AGPL-3.0-only
"""Unit tests of the development login module, against a fake ModuleApi."""

from __future__ import annotations

import asyncio
import re
from typing import Any

import pytest
from synapse.module_api import errors

from usir_synapse.common import constants
from usir_synapse_dev import module as dev
from usir_synapse_dev.module import (
    DEV_LOGIN_PATH,
    DevLoginConfig,
    DevLoginModule,
    DevLoginRequest,
    NotADevServerError,
    handle_dev_login,
    is_dev_server_name,
    parse_request,
    random_localpart,
)


class FakeModuleApi:
    def __init__(self, server_name: str = "hs1.usir.test") -> None:
        self.server_name = server_name
        self.users: set[str] = set()
        self.resources: dict[str, Any] = {}
        self.tokens: list[tuple[str, int]] = []
        self.register_error: errors.SynapseError | None = None

    def register_web_resource(self, path: str, resource: Any) -> None:
        self.resources[path] = resource

    def get_qualified_user_id(self, localpart: str) -> str:
        return f"@{localpart}:{self.server_name}"

    async def check_user_exists(self, user_id: str) -> str | None:
        return user_id if user_id in self.users else None

    async def register_user(self, localpart: str, displayname: str | None = None) -> str:
        if self.register_error is not None:
            raise self.register_error
        user_id = self.get_qualified_user_id(localpart)
        self.users.add(user_id)
        return user_id

    async def create_login_token(self, user_id: str, duration_in_ms: int) -> str:
        self.tokens.append((user_id, duration_in_ms))
        return f"token-{len(self.tokens)}"


def login(api: FakeModuleApi, req: DevLoginRequest, lifetime: int = 120_000) -> dict[str, Any]:
    return asyncio.run(handle_dev_login(api, DevLoginConfig(lifetime), req))  # type: ignore[arg-type]


@pytest.mark.parametrize(
    "name",
    ["hs1.usir.test", "hs2.usir.test", "usir.test", "hs1.usir.test:8448", "HS1.USIR.TEST."],
)
def test_dev_server_names_are_accepted(name: str) -> None:
    assert is_dev_server_name(name)


@pytest.mark.parametrize(
    "name",
    [
        "usir.example",
        "evilusir.test",
        "usir.test.example.com",
        "hs1.usir.test.evil",
        "localhost",
        "[::1]:8448",
        "",
    ],
)
def test_other_server_names_are_rejected(name: str) -> None:
    assert not is_dev_server_name(name)


def test_dev_domain_comes_from_constants() -> None:
    assert constants.DEV_DOMAIN == "usir.test"
    assert all(is_dev_server_name(name) for name in constants.DEV_SERVER_NAMES)


def test_module_refuses_to_load_on_a_real_server() -> None:
    api = FakeModuleApi(server_name="usir.example")
    with pytest.raises(NotADevServerError):
        DevLoginModule(DevLoginConfig(), api)  # type: ignore[arg-type]
    assert api.resources == {}


def test_module_registers_the_endpoint_on_a_dev_server() -> None:
    api = FakeModuleApi()
    DevLoginModule(DevLoginConfig(), api)  # type: ignore[arg-type]
    assert list(api.resources) == ["/_usir/client/v1/auth/dev/login"]
    assert DEV_LOGIN_PATH.startswith(constants.HTTP_CLIENT_V1)


def test_parse_config_defaults_and_bounds() -> None:
    assert DevLoginModule.parse_config(None) == DevLoginConfig(dev.DEFAULT_TOKEN_LIFETIME_MS)
    assert DevLoginModule.parse_config({"token_lifetime_ms": 5000}) == DevLoginConfig(5000)
    for bad in (0, 999, dev.MAX_TOKEN_LIFETIME_MS + 1, True, "5000"):
        with pytest.raises(ValueError):
            DevLoginModule.parse_config({"token_lifetime_ms": bad})
    with pytest.raises(ValueError):
        DevLoginModule.parse_config({"password": "x"})


def test_parse_request_accepts_empty_and_valid_bodies() -> None:
    assert parse_request({}) == DevLoginRequest(None, None)
    assert parse_request({"v": 1, "localpart": "alice", "displayname": "Alice"}) == (
        DevLoginRequest("alice", "Alice")
    )


@pytest.mark.parametrize("localpart", ["", "Alice", "a b", "a:b", "x" * 65, 42, ["a"]])
def test_parse_request_rejects_bad_localparts(localpart: object) -> None:
    with pytest.raises(errors.SynapseError) as raised:
        parse_request({"localpart": localpart})
    assert raised.value.code == 400
    assert raised.value.errcode == "USIR_DEV_INVALID_LOCALPART"


@pytest.mark.parametrize(
    "body", [{"v": 0}, {"v": "1"}, {"v": True}, {"displayname": 3}, {"displayname": "x" * 257}]
)
def test_parse_request_rejects_bad_fields(body: dict[str, Any]) -> None:
    with pytest.raises(errors.SynapseError) as raised:
        parse_request(body)
    assert raised.value.errcode == "USIR_DEV_BAD_REQUEST"


def test_first_login_creates_the_account() -> None:
    api = FakeModuleApi()
    response = login(api, DevLoginRequest("alice", None), lifetime=60_000)
    assert response == {
        "v": 1,
        "login_token": "token-1",
        "user_id": "@alice:hs1.usir.test",
        "new_account": True,
        "takeover_required": False,
        "expires_in_ms": 60_000,
    }
    assert api.tokens == [("@alice:hs1.usir.test", 60_000)]


def test_later_logins_reuse_the_account() -> None:
    api = FakeModuleApi()
    login(api, DevLoginRequest("alice", None))
    response = login(api, DevLoginRequest("alice", None))
    assert response["new_account"] is False
    assert response["login_token"] == "token-2"


def test_lost_registration_race_still_logs_in() -> None:
    api = FakeModuleApi()
    api.register_error = errors.SynapseError(400, "taken", errors.Codes.USER_IN_USE)
    response = login(api, DevLoginRequest("alice", None))
    assert response["new_account"] is False
    assert response["user_id"] == "@alice:hs1.usir.test"


def test_other_registration_errors_propagate() -> None:
    api = FakeModuleApi()
    api.register_error = errors.SynapseError(403, "nope", errors.Codes.FORBIDDEN)
    with pytest.raises(errors.SynapseError):
        login(api, DevLoginRequest("alice", None))
    assert api.tokens == []


def test_random_accounts_look_like_regular_accounts() -> None:
    api = FakeModuleApi()
    first = login(api, DevLoginRequest(None, None))["user_id"]
    second = login(api, DevLoginRequest(None, None))["user_id"]
    pattern = re.compile(r"^@u[a-z2-7]{16}:hs1\.usir\.test$")
    assert pattern.match(first) and pattern.match(second)
    assert first != second
    assert re.fullmatch(r"u[a-z2-7]{16}", random_localpart())
