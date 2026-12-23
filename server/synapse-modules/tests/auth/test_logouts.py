# SPDX-License-Identifier: AGPL-3.0-only
"""Devices whose time is over are logged out, also those Synapse creates a moment later."""

from __future__ import annotations

import logging
from collections.abc import Iterator
from contextlib import contextmanager
from typing import Any

import pytest

from tests.auth.harness import Server
from usir_synapse.auth.logouts import EVERY, KEEP_MS, REPEAT_MS, Logouts, end_txn
from usir_synapse.auth.service import SWEEP_INTERVAL_MS
from usir_synapse.common.testing import resolve

ALICE = "@alice:hs1.usir.test"
BOB = "@bob:hs1.usir.test"


def log_in(server: Server, user_id: str, device_id: str) -> str:
    """Synapse creates a device; returns its access token."""
    return str(resolve(server.api.register_device(user_id, device_id))[1])


def end(server: Server, user_id: str, *device_ids: str) -> None:
    """What ends the devices, without logging them out yet."""
    now = server.api.clock.now_ms
    resolve(server.api.run_db_interaction("test", end_txn, user_id, device_ids, now))


def noted(server: Server) -> list[tuple[str, str]]:
    return server.api.db.query("SELECT user_id, device_id FROM usir_auth_logouts ORDER BY 1, 2")


def deletions(server: Server) -> list[Any]:
    """The device deletions that Synapse was asked for: accounts and devices."""
    return [c.body["devices"] for c in server.admin.calls if c.path.endswith("/delete_devices")]


@pytest.fixture
def logouts(server: Server) -> Logouts:
    server.admin.calls.clear()  # those of the start
    return server.auth.logouts


@contextmanager
def broken(server: Server, *user_ids: str) -> Iterator[None]:
    """Synapse logs nobody out of these accounts."""
    admin = server.module.ctx.admin
    works = admin.logout_devices

    async def logout_devices(user_id: str, device_ids: list[str] | None = None) -> None:
        if user_id in user_ids:
            raise ConnectionError(f"Synapse is restarting: {user_id}")
        await works(user_id, device_ids)

    with pytest.MonkeyPatch.context() as patch:
        patch.setattr(admin, "logout_devices", logout_devices)
        yield


def test_only_what_was_ended_is_logged_out(server: Server, logouts: Logouts) -> None:
    kept, first, second = (log_in(server, ALICE, name) for name in ("KEPT", "ONE", "TWO"))
    log_in(server, BOB, "ONE")
    end(server, ALICE, "ONE", "TWO", "GONE")
    resolve(logouts.log_out(ALICE, ["ONE", "TWO", "GONE"]))
    assert server.api.devices(ALICE) == {"KEPT"} and server.api.devices(BOB) == {"ONE"}
    assert kept in server.api.access_tokens
    assert not {first, second} & set(server.api.access_tokens)
    # Nobody hears that a device goes which was not there.
    assert deletions(server) == [["ONE", "TWO"]]


def test_a_device_created_afterwards_goes_within_a_minute(server: Server, logouts: Logouts) -> None:
    end(server, ALICE, "LATE")
    resolve(logouts.log_out(ALICE, ["LATE"]))
    for _ in range(REPEAT_MS // SWEEP_INTERVAL_MS):
        server.api.clock.advance(SWEEP_INTERVAL_MS)
        log_in(server, ALICE, "LATE")
        server.run_sweep()
        assert server.api.devices(ALICE) == set()
    # After a minute the sweeps are done with it; for a day it is known (test_late_devices.py).
    server.admin.calls.clear()
    server.api.clock.advance(KEEP_MS - REPEAT_MS - 1)
    server.run_sweep()
    assert server.admin.calls == [] and noted(server) == [(ALICE, "LATE")]
    server.api.clock.advance(1)
    server.run_sweep()
    assert server.admin.calls == [] and noted(server) == []


def test_a_logout_that_fails_is_tried_until_it_works(server: Server, logouts: Logouts) -> None:
    log_in(server, ALICE, "ONE")
    end(server, ALICE, "ONE")
    with broken(server, ALICE):
        resolve(logouts.log_out(ALICE, ["ONE"]))  # does not raise: its end stands
        for _ in range(5):
            server.api.clock.advance(REPEAT_MS)
            server.run_sweep()
    assert server.api.devices(ALICE) == {"ONE"}
    server.run_sweep()
    assert server.api.devices(ALICE) == set()
    server.admin.calls.clear()
    server.run_sweep()
    assert server.admin.calls == []


def test_a_logout_that_fails_for_a_day(server: Server, logouts: Logouts) -> None:
    log_in(server, ALICE, "ONE")
    end(server, ALICE, "ONE")
    with broken(server, ALICE):
        server.api.clock.advance(KEEP_MS)
        server.run_sweep()
    assert noted(server) == [(ALICE, "ONE")]
    server.run_sweep()
    assert server.api.devices(ALICE) == set() and noted(server) == []


def test_ended_again_after_the_sweeps_were_done(server: Server, logouts: Logouts) -> None:
    end(server, ALICE, "ONE")
    server.api.clock.advance(REPEAT_MS)
    server.run_sweep()
    end(server, ALICE, "ONE")
    log_in(server, ALICE, "ONE")
    server.run_sweep()
    assert server.api.devices(ALICE) == set()


def test_one_account_does_not_hold_up_the_others(server: Server, logouts: Logouts) -> None:
    for user_id in (ALICE, BOB):
        log_in(server, user_id, "ONE")
        end(server, user_id, "ONE")
    with broken(server, ALICE):
        server.run_sweep()
    assert server.api.devices(ALICE) == {"ONE"} and server.api.devices(BOB) == set()


def test_everything_of_a_deactivated_account(server: Server, logouts: Logouts) -> None:
    end(server, ALICE, "EARLIER")
    log_in(server, ALICE, "ONE")
    log_in(server, BOB, "ONE")
    resolve(logouts.log_out_everything(ALICE))
    assert server.api.devices(ALICE) == set() and server.api.devices(BOB) == {"ONE"}
    log_in(server, ALICE, "TWO")
    log_in(server, ALICE, "THREE")
    server.run_sweep()
    assert server.api.devices(ALICE) == set() and server.api.devices(BOB) == {"ONE"}
    assert noted(server) == [(ALICE, EVERY)]
    # Nothing is kept of it once the sweeps are done.
    server.api.clock.advance(REPEAT_MS)
    server.run_sweep()
    assert noted(server) == []
    # Active again: whoever logs in now stays.
    resolve(logouts.log_out_everything(ALICE))
    resolve(logouts.forget(ALICE))
    log_in(server, ALICE, "FOUR")
    server.run_sweep()
    assert server.api.devices(ALICE) == {"FOUR"} and noted(server) == []


def test_ended_once_more_during_a_round(
    server: Server, logouts: Logouts, monkeypatch: pytest.MonkeyPatch
) -> None:
    """The minute counts from the last end."""
    end(server, ALICE, "ONE")
    server.api.clock.advance(REPEAT_MS)
    admin = server.module.ctx.admin
    works = admin.list_devices

    async def list_devices(user_id: str) -> list[str]:
        devices = await works(user_id)
        end(server, ALICE, "ONE")
        return devices

    with monkeypatch.context() as patch:
        patch.setattr(admin, "list_devices", list_devices)
        server.run_sweep()
    log_in(server, ALICE, "ONE")
    server.run_sweep()
    assert server.api.devices(ALICE) == set() and noted(server) == [(ALICE, "ONE")]


def test_the_logs_name_nobody(
    server: Server, logouts: Logouts, caplog: pytest.LogCaptureFixture
) -> None:
    caplog.set_level(logging.DEBUG)
    log_in(server, ALICE, "ONE")
    end(server, ALICE, "ONE")
    with broken(server, ALICE):
        resolve(logouts.log_out(ALICE, ["ONE"]))
        server.run_sweep()
    server.run_sweep()
    assert [r.levelname for r in caplog.records] == ["WARNING", "WARNING", "INFO"]
    assert "alice" not in caplog.text and "ONE" not in caplog.text
