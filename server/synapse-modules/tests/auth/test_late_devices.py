# SPDX-License-Identifier: AGPL-3.0-only
"""Logins whose device Synapse creates long after the login check let them through.

What happened in between counts: whatever ended the login by then, its device is gone
before the client has the token (``AuthService.on_user_login``).
"""

from __future__ import annotations

import functools
from collections.abc import Callable, Iterator
from contextlib import contextmanager
from typing import Any

import pytest
from synapse.module_api.errors import Codes, SynapseError

from tests.auth.harness import Server, make_server, seed_of
from tests.auth.test_rotation import proof, statement
from usir_synapse.auth.logouts import KEEP_MS, REPEAT_MS
from usir_synapse.auth.takeover import DEFAULT_IDLE_MINUTES
from usir_synapse.common.testing import FakeLogin, resolve

MINUTE = 60_000
HOUR = 60 * MINUTE
EMAIL = "alice@example.org"
KEY, NEW_KEY = seed_of("key1"), seed_of("key2")


@pytest.fixture
def server() -> Server:
    return make_server(email=True)


def slow_login(
    server: Server, result: dict[str, Any], *events: Callable[[], object], takes_ms: int = HOUR
) -> FakeLogin:
    """The login passes the check, ``events`` follow, and only ``takes_ms`` later Synapse
    creates the device. The sweeps are long done with it by then."""
    creates = server.api.register_device

    async def register_device(*args: Any, **kwargs: Any) -> Any:
        patch.undo()  # the events may log in themselves
        for event in events:
            event()
        server.api.clock.advance(takes_ms - REPEAT_MS)
        server.run_sweep()
        server.api.clock.advance(REPEAT_MS)
        server.run_sweep()
        return await creates(*args, **kwargs)

    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(server.api, "register_device", register_device)
        return resolve(server.api.matrix_login(result["login_token"], result["device_id"]))


def is_in(server: Server, login: FakeLogin) -> bool:
    """Whether the login's token is worth anything, and its device there: both or none."""
    there = login.device_id in server.api.devices(login.user_id)
    assert there == (login.access_token in server.api.access_tokens)
    return there


def old_phone(server: Server) -> tuple[str, str]:
    """alice's account with an email address, on one phone: user ID and access token."""
    result = server.email_login(EMAIL)
    return result["user_id"], server.matrix_login(result)


def next_login(server: Server, **extra: Any) -> dict[str, Any]:
    server.api.clock.advance(MINUTE)
    return server.email_login(EMAIL, **extra)


def complete(server: Server, token: str) -> None:
    server.post("/auth/takeover/complete", {"v": 1}, token=token)


def test_a_slow_login_that_nothing_ended(server: Server) -> None:
    user_id, old = old_phone(server)
    slow = slow_login(server, next_login(server), takes_ms=2 * MINUTE)
    assert is_in(server, slow) and old in server.api.access_tokens
    assert resolve(server.auth.takeovers.status(user_id))["new_device_id"] == slow.device_id


def test_replaced_by_a_newer_login(server: Server) -> None:
    user_id, old = old_phone(server)
    results = [next_login(server), next_login(server)]
    tokens: list[str] = []

    def newer() -> None:
        tokens.append(server.matrix_login(results[1]))
        complete(server, tokens[0])

    assert not is_in(server, slow_login(server, results[0], newer))
    assert tokens[0] in server.api.access_tokens and old not in server.api.access_tokens
    assert server.api.devices(user_id) == {results[1]["device_id"]}


def test_a_takeover_that_timed_out(server: Server) -> None:
    user_id, old = old_phone(server)
    # Not one progress report came: the device did not exist.
    timed_out = (DEFAULT_IDLE_MINUTES + 2) * MINUTE
    assert not is_in(server, slow_login(server, next_login(server), takes_ms=timed_out))
    assert old in server.api.access_tokens and len(server.api.devices(user_id)) == 1
    assert resolve(server.auth.takeovers.status(user_id)) == {"v": 1, "state": "none"}


def test_a_passphrase_set_on_the_old_phone(server: Server) -> None:
    user_id, old = old_phone(server)
    body = {"v": 1, "passphrase": "correct horse"}

    def set_it() -> None:
        assert server.request("PUT", "/auth/login_guard", body, token=old) == (200, {"v": 1})

    assert not is_in(server, slow_login(server, next_login(server), set_it))
    assert old in server.api.access_tokens and len(server.api.devices(user_id)) == 1


def test_a_key_that_was_rotated(server: Server) -> None:
    """Whoever had the old key was let in with it just before."""
    phone = server.key_login(KEY)
    token = server.matrix_login(phone)
    stolen = server.key_login(KEY, register=False)
    rotation = proof(server, statement(KEY, NEW_KEY), NEW_KEY)

    def rotate() -> None:
        server.post("/auth/key/rotate", {"v": 1, "proof": rotation}, token=token)

    assert not is_in(server, slow_login(server, stolen, rotate))
    assert server.api.devices(phone["user_id"]) == {phone["device_id"]}
    # Logins with the new key stay, slow or not, and so does the phone.
    tablet = slow_login(server, server.key_login(NEW_KEY, register=False), takes_ms=2 * MINUTE)
    assert is_in(server, tablet)
    assert server.api.devices(phone["user_id"]) == {phone["device_id"], tablet.device_id}


@pytest.mark.parametrize("who", ["the owner", "the operator"])
@pytest.mark.parametrize("takes_ms", [2 * MINUTE, 2 * KEEP_MS])
def test_an_account_that_was_deactivated(server: Server, who: str, takes_ms: int) -> None:
    """No token at all, however long it took: that Synapse knows itself."""
    phone = server.key_login(KEY)
    server.matrix_login(phone)
    user_id = phone["user_id"]
    credential = server.reauth_key(KEY, user_id)["credential"]

    def deactivate() -> None:
        if who == "the owner":
            server.post("/auth/deactivate", {"v": 1, "credential": credential})
        else:
            resolve(server.api.deactivate_account(user_id, by_admin=True))

    with pytest.raises(SynapseError) as refused:
        slow_login(server, server.key_login(KEY, register=False), deactivate, takes_ms=takes_ms)
    assert (refused.value.code, refused.value.errcode) == (403, Codes.USER_DEACTIVATED)
    assert server.api.devices(user_id) == set()
    assert user_id not in {owner for owner, _ in server.api.access_tokens.values()}


def test_what_ended_is_kept_for_a_day(server: Server) -> None:
    _, old = old_phone(server)
    results = [next_login(server), next_login(server)]
    slow = slow_login(server, results[0], lambda: server.matrix_login(results[1]), takes_ms=KEEP_MS)
    # No login takes a day. The newer one timed out later than it was replaced.
    assert is_in(server, slow) and old in server.api.access_tokens
    rows = server.api.db.query("SELECT device_id FROM usir_auth_logouts")
    assert rows == [(results[1]["device_id"],)]


@contextmanager
def no_logouts(server: Server) -> Iterator[None]:
    async def unavailable(user_id: str, device_ids: list[str]) -> None:
        if device_ids:
            raise ConnectionError("the database is overloaded")

    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(server.module.ctx.admin, "logout_devices", unavailable)
        yield


@pytest.mark.parametrize("ended_by", ["a newer login", "a key rotation"])
def test_nobody_gets_the_token_when_the_logout_fails(server: Server, ended_by: str) -> None:
    """The sweeps are done with the device, so it can only be this login's."""
    if ended_by == "a newer login":
        user_id, token = old_phone(server)
        results = [next_login(server), next_login(server)]
        end = functools.partial(server.matrix_login, results[1])
        stays = {results[1]["device_id"], server.api.access_tokens[token][1]}
    else:
        phone = server.key_login(KEY)
        user_id, token = phone["user_id"], server.matrix_login(phone)
        results = [server.key_login(KEY, register=False)]
        body = {"v": 1, "proof": proof(server, statement(KEY, NEW_KEY), NEW_KEY)}
        end = functools.partial(server.post, "/auth/key/rotate", body, token=token)
        stays = {phone["device_id"]}
    late = results[0]["device_id"]
    with no_logouts(server):
        # The takeover of the newer login has not timed out by then.
        with pytest.raises(ConnectionError):
            slow_login(server, results[0], end, takes_ms=2 * MINUTE)
        assert server.api.devices(user_id) == stays | {late}
        server.run_sweep()
    # The device that nobody can use is not left behind either.
    server.run_sweep()
    assert server.api.devices(user_id) == stays


def test_a_logout_that_fails_does_not_stop_the_next_login(server: Server) -> None:
    """The device is one from before the rotation: the sweep still sees to it."""
    phone = server.key_login(KEY)
    token = server.matrix_login(phone)
    old = server.matrix_login(server.key_login(KEY, register=False))
    body = {"v": 1, "proof": proof(server, statement(KEY, NEW_KEY), NEW_KEY)}
    with no_logouts(server):
        server.post("/auth/key/rotate", body, token=token)
        tablet = server.key_login(NEW_KEY, register=False)
        new = server.matrix_login(tablet)
        assert {old, new} <= server.api.access_tokens.keys()
    server.api.clock.advance(MINUTE)
    server.run_sweep()
    assert old not in server.api.access_tokens and new in server.api.access_tokens


def test_an_ordinary_login_asks_synapse_no_more_than_before(server: Server) -> None:
    result = server.email_login(EMAIL)
    server.admin.calls.clear()
    server.matrix_login(result)
    assert len(server.admin.calls) == 1  # the login check: which devices there are
