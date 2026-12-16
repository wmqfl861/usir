# SPDX-License-Identifier: AGPL-3.0-only
"""Single-device takeover: a new login replaces the old device, or times out."""

from __future__ import annotations

from typing import Any

import pytest
from synapse.module_api.errors import SynapseError

from tests.auth.harness import Server, errcode
from usir_synapse.common.testing import resolve

ALICE = "@alice:hs1.usir.test"
MINUTE = 60_000
NOT_FOUND = "USIR_AUTH_TAKEOVER_NOT_FOUND"


def log_in(server: Server, *, new_account: bool = False) -> tuple[dict[str, Any], str]:
    """A verified login of alice on a new device: the result and the access token."""
    if ALICE not in server.api.users:
        resolve(server.api.register_user("alice"))
    result = resolve(server.auth.logins.issue(ALICE, kind="email", new_account=new_account)).body()
    return result, server.matrix_login(result)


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


def test_no_takeover_once_the_old_devices_are_gone(server: Server) -> None:
    _, old = log_in(server, new_account=True)
    resolve(server.api.invalidate_access_token(old))  # the user logged the old phone out
    result, token = log_in(server)
    assert result["takeover_required"] is False
    assert status(server, token) == {"v": 1, "state": "none"}


def test_takeover_routes_need_a_login(server: Server) -> None:
    for method, path in (
        ("GET", "/auth/takeover/status"),
        ("POST", "/auth/takeover/progress"),
        ("POST", "/auth/takeover/complete"),
    ):
        with pytest.raises(SynapseError) as raised:
            server.request(method, path, {"v": 1} if method == "POST" else None)
        assert raised.value.code == 401
