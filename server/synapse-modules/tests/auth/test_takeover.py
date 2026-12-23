# SPDX-License-Identifier: AGPL-3.0-only
"""Single-device takeover: a new login replaces the old device, or times out."""

from __future__ import annotations

from collections.abc import Callable, Iterator
from contextlib import contextmanager
from typing import Any

import pytest
from synapse.module_api.errors import SynapseError

from tests.auth.harness import Server, errcode
from usir_synapse.common.testing import resolve

ALICE = "@alice:hs1.usir.test"
MINUTE = 60_000
NOT_FOUND = "USIR_AUTH_TAKEOVER_NOT_FOUND"


def verified(server: Server, *, new_account: bool = False) -> dict[str, Any]:
    """The login result of alice, who has shown who she is; no device yet."""
    return resolve(server.auth.logins.issue(ALICE, kind="email", new_account=new_account)).body()


def log_in(server: Server, *, new_account: bool = False) -> tuple[dict[str, Any], str]:
    """A verified login of alice on a new device: the result and the access token."""
    if ALICE not in server.api.users:
        resolve(server.api.register_user("alice"))
    result = verified(server, new_account=new_account)
    return result, server.matrix_login(result)


def let_in(server: Server) -> str:
    """A login that passed the check, but Synapse has not created its device yet."""
    device_id = str(verified(server)["device_id"])
    used = resolve(server.auth.logins.check_login(ALICE, device_id, None, [], "usir"))
    assert used == "NOT_SPAM"
    return device_id


def status(server: Server, token: str) -> dict[str, Any]:
    status_code, body = server.request("GET", "/auth/takeover/status", token=token)
    assert status_code == 200
    return body


def fails(server: Server, path: str, token: str) -> str:
    error = server.fails("POST", path, {"v": 1}, token=token)
    assert error.code == 404
    return errcode(error)


@pytest.fixture
def two_devices(server: Server) -> tuple[str, str, dict[str, Any]]:
    """alice on her old phone, and a new phone logging in: (old token, new token, result)."""
    _, old = log_in(server, new_account=True)
    result, new = log_in(server)
    return old, new, result


def test_the_first_device_is_no_takeover(server: Server) -> None:
    result, token = log_in(server, new_account=True)
    assert result["takeover_required"] is False
    assert status(server, token) == {"v": 1, "state": "none"}
    assert fails(server, "/auth/takeover/progress", token) == NOT_FOUND
    assert fails(server, "/auth/takeover/complete", token) == NOT_FOUND


def test_a_login_on_an_account_with_a_device_is_a_takeover(
    server: Server, two_devices: tuple[str, str, dict[str, Any]]
) -> None:
    old, new, result = two_devices
    assert result["takeover_required"] is True
    expected = {
        "v": 1,
        "state": "pending",
        "new_device_id": result["device_id"],
        "expires_ts": server.api.clock.now_ms + 10 * MINUTE,
    }
    assert status(server, old) == status(server, new) == expected
    assert len(server.api.devices(ALICE)) == 2  # both are logged in for now


def test_completing_logs_the_old_device_out(
    server: Server, two_devices: tuple[str, str, dict[str, Any]]
) -> None:
    old, new, result = two_devices
    # The old device never takes part: it may be lost.
    assert server.post("/auth/takeover/complete", {"v": 1}, token=new) == {"v": 1}
    assert server.api.devices(ALICE) == {result["device_id"]}
    assert old not in server.api.access_tokens
    assert status(server, new) == {"v": 1, "state": "none"}
    assert fails(server, "/auth/takeover/complete", new) == NOT_FOUND


def test_only_the_new_device_reports_or_completes(
    server: Server, two_devices: tuple[str, str, dict[str, Any]]
) -> None:
    old, _, _ = two_devices
    assert fails(server, "/auth/takeover/progress", old) == NOT_FOUND
    assert fails(server, "/auth/takeover/complete", old) == NOT_FOUND
    assert len(server.api.devices(ALICE)) == 2


def test_ten_minutes_without_progress_log_the_new_device_out(
    server: Server, two_devices: tuple[str, str, dict[str, Any]]
) -> None:
    old, new, result = two_devices
    server.api.clock.advance(10 * MINUTE - 1)
    server.run_sweep()
    assert len(server.api.devices(ALICE)) == 2
    server.api.clock.advance(1)
    # Past the deadline the takeover is over, even before the sweep comes round.
    assert status(server, old) == {"v": 1, "state": "none"}
    assert fails(server, "/auth/takeover/progress", new) == NOT_FOUND
    assert fails(server, "/auth/takeover/complete", new) == NOT_FOUND
    server.run_sweep()
    assert result["device_id"] not in server.api.devices(ALICE)
    assert len(server.api.devices(ALICE)) == 1  # the old device stays
    assert server.api.db.query("SELECT user_id FROM usir_auth_takeovers") == []


def test_progress_renews_the_deadline(
    server: Server, two_devices: tuple[str, str, dict[str, Any]]
) -> None:
    _, new, result = two_devices
    for _ in range(5):  # a large backup: 45 minutes in all
        server.api.clock.advance(9 * MINUTE)
        answer = server.post("/auth/takeover/progress", {"v": 1}, token=new)
        assert answer["expires_ts"] == server.api.clock.now_ms + 10 * MINUTE
        server.run_sweep()
        assert result["device_id"] in server.api.devices(ALICE)
    server.post("/auth/takeover/complete", {}, token=new)
    assert server.api.devices(ALICE) == {result["device_id"]}


def test_the_idle_time_is_tunable(
    server: Server, two_devices: tuple[str, str, dict[str, Any]]
) -> None:
    _, new, _ = two_devices
    resolve(server.module.ctx.tunables.update({"auth.takeover_idle_minutes": 30}))
    answer = server.post("/auth/takeover/progress", {"v": 1}, token=new)
    assert answer["expires_ts"] == server.api.clock.now_ms + 30 * MINUTE


def test_a_newer_login_replaces_a_pending_takeover(
    server: Server, two_devices: tuple[str, str, dict[str, Any]]
) -> None:
    old, new, first = two_devices
    second, newest = log_in(server)
    assert second["takeover_required"] is True
    assert first["device_id"] not in server.api.devices(ALICE)
    assert new not in server.api.access_tokens
    assert status(server, old)["new_device_id"] == second["device_id"]
    server.post("/auth/takeover/complete", {"v": 1}, token=newest)
    assert server.api.devices(ALICE) == {second["device_id"]}


def test_a_device_replaced_before_synapse_created_it(server: Server) -> None:
    """The login check let the first new phone through; the second one overtook it."""
    _, old = log_in(server, new_account=True)
    first = let_in(server)
    second, newest = log_in(server)
    resolve(server.api.register_device(ALICE, first))  # only now
    assert first in server.api.devices(ALICE)
    server.run_sweep()
    assert first not in server.api.devices(ALICE)
    assert status(server, old)["new_device_id"] == second["device_id"]
    server.post("/auth/takeover/complete", {"v": 1}, token=newest)
    assert server.api.devices(ALICE) == {second["device_id"]}


@contextmanager
def meanwhile(server: Server, event: Callable[[], object]) -> Iterator[None]:
    """``event`` happens once, right after the account's devices were listed."""
    admin = server.module.ctx.admin
    works = admin.list_devices
    waiting = [event]

    async def list_devices(user_id: str) -> list[str]:
        devices = await works(user_id)
        while waiting:
            waiting.pop()()
        return devices

    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(admin, "list_devices", list_devices)
        yield
    assert not waiting


def test_two_logins_at_the_same_moment(server: Server) -> None:
    """Both see only the old phone. Whichever is second replaces the other."""
    first, old = log_in(server, new_account=True)
    second = verified(server)
    with meanwhile(server, lambda: log_in(server)):
        new = server.matrix_login(second)
    assert server.api.devices(ALICE) == {first["device_id"], second["device_id"]}
    assert status(server, old)["new_device_id"] == second["device_id"]
    server.post("/auth/takeover/complete", {"v": 1}, token=new)
    assert server.api.devices(ALICE) == {second["device_id"]}


def test_two_first_logins_at_the_same_moment(server: Server) -> None:
    """Without an old phone neither is a takeover: both are in, until the next takeover
    completes (docs/threat-models/wp1-login.md)."""
    resolve(server.api.register_user("alice"))
    first = verified(server)
    with meanwhile(server, lambda: log_in(server)):
        token = server.matrix_login(first)
    assert len(server.api.devices(ALICE)) == 2
    assert status(server, token) == {"v": 1, "state": "none"}
    last, new = log_in(server)
    server.post("/auth/takeover/complete", {"v": 1}, token=new)
    assert server.api.devices(ALICE) == {last["device_id"]}


def test_a_login_right_before_a_takeover_completes(
    server: Server, two_devices: tuple[str, str, dict[str, Any]]
) -> None:
    """The newer login wins, and the old phone stays: nothing was completed."""
    old, new, _ = two_devices
    newer = verified(server)
    with meanwhile(server, lambda: server.matrix_login(newer)):
        assert fails(server, "/auth/takeover/complete", new) == NOT_FOUND
    assert new not in server.api.access_tokens and old in server.api.access_tokens
    assert status(server, old)["new_device_id"] == newer["device_id"]
    assert len(server.api.devices(ALICE)) == 2


def test_a_takeover_that_completes_right_before_a_login(
    server: Server, two_devices: tuple[str, str, dict[str, Any]]
) -> None:
    """The phone that has just taken over is the old one now."""
    old, new, first = two_devices
    newer = verified(server)
    with meanwhile(server, lambda: server.post("/auth/takeover/complete", {"v": 1}, token=new)):
        server.matrix_login(newer)
    assert old not in server.api.access_tokens
    assert server.api.devices(ALICE) == {first["device_id"], newer["device_id"]}
    assert status(server, new)["new_device_id"] == newer["device_id"]


def test_a_takeover_that_times_out_while_it_completes(
    server: Server, two_devices: tuple[str, str, dict[str, Any]]
) -> None:
    old, new, _ = two_devices
    with meanwhile(server, lambda: server.api.clock.advance(10 * MINUTE)):
        assert fails(server, "/auth/takeover/complete", new) == NOT_FOUND
    assert old in server.api.access_tokens
    server.run_sweep()
    assert new not in server.api.access_tokens and old in server.api.access_tokens


@pytest.mark.parametrize("way", ["replaced", "completed", "timed out"])
def test_a_logout_that_fails_is_made_up_for(
    server: Server,
    two_devices: tuple[str, str, dict[str, Any]],
    monkeypatch: pytest.MonkeyPatch,
    way: str,
) -> None:
    """The takeover ends all the same, and the sweep logs out who lost it."""
    old, new, _ = two_devices

    async def unavailable(*args: Any, **kwargs: Any) -> None:
        raise ConnectionError("Synapse is restarting")

    with monkeypatch.context() as patch:
        patch.setattr(server.module.ctx.admin, "logout_devices", unavailable)
        if way == "replaced":
            log_in(server)
        elif way == "completed":
            assert server.post("/auth/takeover/complete", {"v": 1}, token=new) == {"v": 1}
        else:
            server.api.clock.advance(10 * MINUTE)
            server.run_sweep()
        assert server.api.db.query("SELECT COUNT(*) FROM usir_auth_takeovers") == [
            (1 if way == "replaced" else 0,)
        ]
    lost, stays = (old, new) if way == "completed" else (new, old)
    assert lost in server.api.access_tokens
    server.api.clock.advance(5 * MINUTE)
    server.run_sweep()
    assert lost not in server.api.access_tokens and stays in server.api.access_tokens


def test_no_takeover_once_the_old_devices_are_gone(server: Server) -> None:
    _, old = log_in(server, new_account=True)
    resolve(server.api.invalidate_access_token(old))  # the user logged the old phone out
    result, token = log_in(server)
    assert result["takeover_required"] is False
    assert status(server, token) == {"v": 1, "state": "none"}


def test_no_takeover_goes_on_once_every_device_is_gone(
    server: Server, two_devices: tuple[str, str, dict[str, Any]]
) -> None:
    for token in two_devices[:2]:
        resolve(server.api.invalidate_access_token(token))
    result, token = log_in(server)
    assert result["takeover_required"] is False
    assert status(server, token) == {"v": 1, "state": "none"}
    server.api.clock.advance(10 * MINUTE)
    server.run_sweep()
    assert server.api.devices(ALICE) == {result["device_id"]}


def test_the_new_phone_logging_out_ends_the_takeover(
    server: Server, two_devices: tuple[str, str, dict[str, Any]]
) -> None:
    """The new phone cancels and logs itself out: the old phone stops being asked at once,
    not only when the idle deadline passes (reported by WP3)."""
    old, new, result = two_devices
    resolve(server.api.invalidate_access_token(new))  # what the new phone's /logout does
    assert status(server, old) == {"v": 1, "state": "none"}
    assert server.api.db.query("SELECT user_id FROM usir_auth_takeovers") == []
    assert result["device_id"] not in server.api.devices(ALICE)
    assert len(server.api.devices(ALICE)) == 1 and old in server.api.access_tokens


def test_logging_the_old_phone_out_leaves_the_takeover(
    server: Server, two_devices: tuple[str, str, dict[str, Any]]
) -> None:
    """Only the waited-on device ending matters: logging another device out is no cancel."""
    old, new, result = two_devices
    resolve(server.api.invalidate_access_token(old))
    assert status(server, new)["new_device_id"] == result["device_id"]
    assert server.api.db.query("SELECT new_device_id FROM usir_auth_takeovers") == [
        (result["device_id"],)
    ]


def test_takeover_routes_need_a_login(server: Server) -> None:
    for method, path in (
        ("GET", "/auth/takeover/status"),
        ("POST", "/auth/takeover/progress"),
        ("POST", "/auth/takeover/complete"),
    ):
        with pytest.raises(SynapseError) as raised:
            server.request(method, path, {"v": 1} if method == "POST" else None)
        assert raised.value.code == 401
