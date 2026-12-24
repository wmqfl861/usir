# SPDX-License-Identifier: AGPL-3.0-only
"""Unit tests of the development login module, against a fake ModuleApi."""

from __future__ import annotations

import re
from types import SimpleNamespace
from typing import Any

import pytest
from synapse.module_api import errors

from tests import contracts
from usir_synapse import UsirModule
from usir_synapse.common import constants, registry
from usir_synapse.common.error_codes import ERROR_CODES
from usir_synapse.common.ratelimit import AddressRateLimiter, Limit, RateLimitedError
from usir_synapse.common.router import Group, router_for
from usir_synapse.common.state import MemoryStateStore
from usir_synapse.common.testing import FakeAdminApi, FakeModuleApi, FakeRequest, resolve
from usir_synapse_dev import module as dev
from usir_synapse_dev.module import (
    DELETE_ROOM_PATH,
    DEV_LOGIN_PATH,
    DM_RULES_PATH,
    DevLoginConfig,
    DevLoginModule,
    DevLoginRequest,
    NotADevServerError,
    handle_dev_login,
    is_dev_server_name,
    parse_request,
    random_localpart,
)


def login(api: FakeModuleApi, req: DevLoginRequest, lifetime: int = 120_000) -> dict[str, Any]:
    return resolve(handle_dev_login(api, DevLoginConfig(lifetime), req))  # type: ignore[arg-type]


def post(api: FakeModuleApi, body: bytes) -> tuple[int, dict[str, Any]]:
    request = FakeRequest("POST", DEV_LOGIN_PATH, body=body)
    return contracts.dispatch(router_for(api), Group.CLIENT, request)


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


def test_module_adds_the_route_to_the_shared_router() -> None:
    api = FakeModuleApi()
    DevLoginModule(DevLoginConfig(), api)  # type: ignore[arg-type]
    assert DEV_LOGIN_PATH == constants.HTTP_CLIENT_V1 + "/auth/dev/login"
    routes = router_for(api).routes(Group.CLIENT)  # type: ignore[arg-type]
    assert sorted((r.method, r.template, r.owner, r.access.value) for r in routes) == [
        ("GET", "/auth/dev/dm_rules", "dev", "user"),
        ("POST", "/auth/dev/delete_room", "dev", "user"),
        ("POST", "/auth/dev/login", "dev", "none"),
        ("PUT", "/auth/dev/dm_rules", "dev", "user"),
    ]
    status, body = post(api, b'{"localpart": "alice"}')
    assert status == 200 and body["user_id"] == "@alice:hs1.usir.test"
    assert post(api, b"")[1]["new_account"] is True  # an empty body makes a random account


def test_bad_bodies_are_rejected_through_the_router() -> None:
    api = FakeModuleApi()
    DevLoginModule(DevLoginConfig(), api)  # type: ignore[arg-type]
    for body, errcode in (
        (b"[]", "M_BAD_JSON"),
        (b'{"localpart": "A"}', "USIR_DEV_INVALID_LOCALPART"),
    ):
        with pytest.raises(errors.SynapseError) as raised:
            post(api, body)
        assert raised.value.errcode == errcode


def test_works_next_to_the_main_module() -> None:
    api = FakeModuleApi()
    DevLoginModule(DevLoginConfig(), api)  # type: ignore[arg-type]
    main = UsirModule(UsirModule.parse_config({}), api, http=FakeAdminApi(api))  # type: ignore[arg-type]
    assert resolve(main.started)
    assert post(api, b'{"localpart": "bob"}')[0] == 200
    assert len(api.resources) == 4


def test_dev_error_codes_are_registered() -> None:
    for code in ("USIR_DEV_BAD_REQUEST", "USIR_DEV_INVALID_LOCALPART"):
        assert ERROR_CODES[code].http == 400


def test_parse_config_defaults_and_bounds() -> None:
    assert DevLoginModule.parse_config(None) == DevLoginConfig(dev.DEFAULT_TOKEN_LIFETIME_MS)
    assert DevLoginModule.parse_config({"token_lifetime_ms": 5000}) == DevLoginConfig(5000)
    for bad in (0, 999, dev.MAX_TOKEN_LIFETIME_MS + 1, True, "5000"):
        with pytest.raises(ValueError):
            DevLoginModule.parse_config({"token_lifetime_ms": bad})
    with pytest.raises(ValueError):
        DevLoginModule.parse_config({"password": "x"})


def test_the_dm_rules_at_start_up() -> None:
    assert DevLoginModule.parse_config({}) == DevLoginConfig(dm_rooms=False, dm_two_person=True)
    both = DevLoginModule.parse_config({"dm_rules": {"rooms": True, "two_person": True}})
    assert (both.dm_rooms, both.dm_two_person) == (True, True)
    off = DevLoginModule.parse_config({"dm_rules": {"two_person": False}})
    assert (off.dm_rooms, off.dm_two_person) == (False, False)
    for bad in ({"rooms": 1}, {"rooms": "yes"}, {"third": True}, [], {"rooms": None}):
        with pytest.raises(ValueError):
            DevLoginModule.parse_config({"dm_rules": bad})


def test_the_limits_by_address_can_be_off(monkeypatch: pytest.MonkeyPatch) -> None:
    # Puts the method back after the test: the switch holds for the whole process.
    monkeypatch.setattr(AddressRateLimiter, "check", AddressRateLimiter.check)
    limiter = AddressRateLimiter(MemoryStateStore(), lambda: 0)

    def load(config: dict[str, Any]) -> None:
        DevLoginModule(DevLoginModule.parse_config(config), FakeModuleApi())  # type: ignore[arg-type]

    def ask(who: str) -> None:
        resolve(limiter.check("dev", who, Limit(per_second=1, burst=1)))

    for config in ({}, {"address_limits": True}):
        load(config)
    callers = ("192.0.2.1", "2001:db8::1", "@alice:hs1.usir.test")
    for who in callers:
        ask(who)
        with pytest.raises(RateLimitedError):
            ask(who)
    load({"address_limits": False})
    ask(callers[0])
    ask(callers[1])
    with pytest.raises(RateLimitedError):
        ask(callers[2])  # An account: some limits count those with the same limiter.
    for bad in (0, "no", None):
        with pytest.raises(ValueError):
            DevLoginModule.parse_config({"address_limits": bad})


def dm_rules_call(
    api: FakeModuleApi, method: str, body: bytes = b"", token: str | None = None
) -> tuple[int, dict[str, Any]]:
    request = FakeRequest(method, DM_RULES_PATH, body=body, access_token=token)
    return contracts.dispatch(router_for(api), Group.CLIENT, request)


def test_the_dm_rules_are_switched_for_the_whole_server() -> None:
    api = FakeModuleApi()
    config = DevLoginModule.parse_config({"dm_rules": {"rooms": True}})
    module = DevLoginModule(config, api)  # type: ignore[arg-type]
    assert registry.lookup(api, registry.DM_RULES) is module.dm_rules  # type: ignore[arg-type]
    token = api.login("alice")
    assert dm_rules_call(api, "GET", token=token) == (
        200,
        {"v": 1, "rooms": True, "two_person": True},
    )
    status, body = dm_rules_call(api, "PUT", b'{"v": 1, "two_person": false}', token)
    assert (status, body) == (200, {"v": 1, "rooms": True, "two_person": False})
    assert (module.dm_rules.rooms, module.dm_rules.two_person) == (True, False)
    assert dm_rules_call(api, "PUT", b'{"rooms": false}', token)[1]["rooms"] is False
    assert dm_rules_call(api, "PUT", b"{}", token)[1] == {
        "v": 1,
        "rooms": False,
        "two_person": False,
    }
    for bad in (b'{"rooms": 0}', b'{"three": true}', b'{"v": 0}', b"[]"):
        with pytest.raises(errors.SynapseError) as raised:
            dm_rules_call(api, "PUT", bad, token)
        assert raised.value.code == 400, bad
    with pytest.raises(errors.SynapseError) as raised:
        dm_rules_call(api, "GET")
    assert raised.value.errcode == "M_MISSING_TOKEN"


def test_a_room_is_deleted_with_its_members(monkeypatch: pytest.MonkeyPatch) -> None:
    api = FakeModuleApi()
    DevLoginModule(DevLoginConfig(), api)  # type: ignore[arg-type]
    deleted: list[str] = []

    async def delete_room(of: Any, room_id: str) -> None:
        assert of is api
        deleted.append(room_id)

    async def simple_delete(table: str, keyvalues: dict[str, Any], desc: str) -> None:
        assert (table, keyvalues) == ("room_retention", {"room_id": deleted[-1]})

    monkeypatch.setattr(dev, "delete_room", delete_room)
    store = SimpleNamespace(db_pool=SimpleNamespace(simple_delete=simple_delete))
    hs = SimpleNamespace(get_datastores=lambda: SimpleNamespace(main=store))
    monkeypatch.setattr(api, "_hs", hs, raising=False)

    def ask(body: bytes, token: str | None) -> tuple[int, dict[str, Any]]:
        request = FakeRequest("POST", DELETE_ROOM_PATH, body=body, access_token=token)
        return contracts.dispatch(router_for(api), Group.CLIENT, request)

    token = api.login("alice")
    assert ask(b'{"v": 1, "room_id": "!over:hs1.usir.test"}', token) == (200, {"v": 1})
    assert deleted == ["!over:hs1.usir.test"]
    for bad in (b"{}", b'{"room_id": 1}', b'{"room_id": "#a:b"}', b'{"room_id": "!a", "v": 0}'):
        with pytest.raises(errors.SynapseError) as raised:
            ask(bad, token)
        assert raised.value.errcode == "USIR_DEV_BAD_REQUEST", bad
    with pytest.raises(errors.SynapseError) as raised:
        ask(b'{"room_id": "!over:hs1.usir.test"}', None)
    assert raised.value.errcode == "M_MISSING_TOKEN"
    assert deleted == ["!over:hs1.usir.test"]


def test_parse_request_accepts_empty_and_valid_bodies() -> None:
    assert parse_request({}) == DevLoginRequest(None, None)
    assert parse_request({"v": 1, "localpart": "alice", "displayname": "Alice"}) == (
        DevLoginRequest("alice", "Alice")
    )


@pytest.mark.parametrize("localpart", ["", "Alice", "a b", "a:b", "alice\n", "x" * 65, 42, ["a"]])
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
    assert re.fullmatch(r"[A-Z2-7]{16}", response.pop("device_id"))
    assert response == {
        "v": 1,
        "login_token": "login-token-1",
        "user_id": "@alice:hs1.usir.test",
        "new_account": True,
        "takeover_required": False,
        "expires_in_ms": 60_000,
    }
    assert api.login_tokens == [("@alice:hs1.usir.test", 60_000)]


def with_auth() -> FakeModuleApi:
    api = FakeModuleApi()
    DevLoginModule(DevLoginConfig(), api)  # type: ignore[arg-type]
    main = UsirModule(UsirModule.parse_config({}), api, http=FakeAdminApi(api))  # type: ignore[arg-type]
    assert resolve(main.started)
    return api


def test_with_auth_the_token_comes_with_a_grant() -> None:
    api = with_auth()
    first = post(api, b'{"localpart": "alice"}')[1]
    # Any device, or none: a development login leaves the device open ...
    resolve(api.matrix_login(first["login_token"]))
    second = post(api, b'{"localpart": "alice"}')[1]
    resolve(api.matrix_login(second["login_token"], second["device_id"]))
    assert len(api.devices("@alice:hs1.usir.test")) == 2
    # ... and never starts a takeover.
    assert second["takeover_required"] is False
    assert api.login_token_info[second["login_token"]].auth_provider_id == "usir"


def test_with_auth_other_logins_are_still_refused() -> None:
    api = with_auth()
    post(api, b'{"localpart": "alice"}')
    with pytest.raises(errors.SynapseError) as raised:
        resolve(api.matrix_login(user_id="@alice:hs1.usir.test"))  # e.g. a password
    # As Synapse answers it: the code of the login check replaces M_FORBIDDEN.
    assert raised.value.error_dict(None)["errcode"] == "USIR_AUTH_LOGIN_NOT_ALLOWED"


def test_later_logins_reuse_the_account() -> None:
    api = FakeModuleApi()
    login(api, DevLoginRequest("alice", None))
    response = login(api, DevLoginRequest("alice", None))
    assert response["new_account"] is False
    assert response["login_token"] == "login-token-2"


def test_lost_registration_race_still_logs_in() -> None:
    api = FakeModuleApi()
    api.register_user_error = errors.SynapseError(400, "taken", errors.Codes.USER_IN_USE)
    response = login(api, DevLoginRequest("alice", None))
    assert response["new_account"] is False
    assert response["user_id"] == "@alice:hs1.usir.test"


def test_other_registration_errors_propagate() -> None:
    api = FakeModuleApi()
    api.register_user_error = errors.SynapseError(403, "nope", errors.Codes.FORBIDDEN)
    with pytest.raises(errors.SynapseError):
        login(api, DevLoginRequest("alice", None))
    assert api.login_tokens == []


def test_random_accounts_look_like_regular_accounts() -> None:
    api = FakeModuleApi()
    first = login(api, DevLoginRequest(None, None))["user_id"]
    second = login(api, DevLoginRequest(None, None))["user_id"]
    pattern = re.compile(r"^@u[a-z2-7]{16}:hs1\.usir\.test$")
    assert pattern.match(first) and pattern.match(second)
    assert first != second
    assert re.fullmatch(r"u[a-z2-7]{16}", random_localpart())
