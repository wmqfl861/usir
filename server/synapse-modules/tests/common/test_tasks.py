# SPDX-License-Identifier: AGPL-3.0-only
"""Periodic and delayed background tasks."""

from __future__ import annotations

import pytest
from twisted.internet import defer

from usir_synapse.common.tasks import Tasks
from usir_synapse.common.testing import FakeModuleApi, resolve


def test_periodic_tasks_use_synapse_looping_calls() -> None:
    api = FakeModuleApi()
    tasks = Tasks(api)  # type: ignore[arg-type]
    runs: list[str] = []

    async def purge() -> None:
        runs.append("purge")

    tasks.every("retention_purge", 60_000, purge)
    (call,) = api.looping_calls
    assert (call.msec, call.desc) == (60_000, "usir_retention_purge")
    api.run_looping_call("usir_retention_purge")
    assert runs == ["purge"]
    assert resolve(tasks.run_now("retention_purge")) is True
    assert runs == ["purge", "purge"]
    assert tasks.runs_periodic_tasks
    with pytest.raises(RuntimeError, match="twice"):
        tasks.every("retention_purge", 60_000, purge)
    with pytest.raises(ValueError, match="once a second"):
        tasks.every("fast", 999, purge)


def test_periodic_tasks_only_run_on_the_background_process() -> None:
    api = FakeModuleApi(worker_name="client1", run_background_tasks=False)
    tasks = Tasks(api)  # type: ignore[arg-type]

    async def purge() -> None:
        raise AssertionError("must not run here")

    tasks.every("retention_purge", 60_000, purge)
    assert api.looping_calls == [] and not tasks.runs_periodic_tasks


def test_a_run_still_going_is_not_overlapped(caplog: pytest.LogCaptureFixture) -> None:
    caplog.set_level("INFO")
    api = FakeModuleApi()
    tasks = Tasks(api)  # type: ignore[arg-type]
    gate: defer.Deferred[None] = defer.Deferred()
    runs = 0

    async def slow() -> None:
        nonlocal runs
        runs += 1
        await gate

    tasks.every("slow", 1000, slow)
    first = defer.ensureDeferred(tasks.run_now("slow"))
    assert not first.called
    assert resolve(tasks.run_now("slow")) is False  # skipped
    gate.callback(None)
    assert resolve(first) is True
    assert runs == 1
    assert "still running" in caplog.text


def test_a_failing_run_is_logged_and_the_next_one_runs(caplog: pytest.LogCaptureFixture) -> None:
    api = FakeModuleApi()
    tasks = Tasks(api)  # type: ignore[arg-type]
    runs = 0

    async def flaky() -> None:
        nonlocal runs
        runs += 1
        if runs == 1:
            raise RuntimeError("boom")

    tasks.every("flaky", 1000, flaky)
    assert resolve(tasks.run_now("flaky")) is True
    assert resolve(tasks.run_now("flaky")) is True
    assert runs == 2
    assert "periodic task flaky failed" in caplog.text


def test_delayed_tasks_replace_and_cancel(caplog: pytest.LogCaptureFixture) -> None:
    api = FakeModuleApi()
    tasks = Tasks(api)  # type: ignore[arg-type]
    runs: list[str] = []

    def task(name: str):  # type: ignore[no-untyped-def]
        async def run() -> None:
            runs.append(name)
            if name == "broken":
                raise RuntimeError("boom")

        return run

    tasks.later("expire", 5000, task("first"))
    tasks.later("expire", 8000, task("second"))  # replaces the first
    assert [c.desc for c in api.delayed_calls] == ["usir_expire", "usir_expire"]
    assert api.delayed_calls[0].cancelled
    api.advance(7999)
    assert runs == []
    api.advance(1)
    assert runs == ["second"]
    assert tasks.cancel("expire") is False  # already ran

    tasks.later("other", 1000, task("never"))
    assert tasks.cancel("other") is True
    api.advance(5000)
    assert runs == ["second"]

    tasks.later("broken", 10, task("broken"))
    api.advance(10)
    assert runs == ["second", "broken"]
    assert "delayed task broken failed" in caplog.text


def test_synapse_is_not_told_the_id_in_a_name() -> None:
    """It keeps numbers for its metrics under every description until it restarts."""
    api = FakeModuleApi()
    tasks = Tasks(api)  # type: ignore[arg-type]
    runs: list[str] = []
    names = ["community_!a:hs1.usir.test", "community_!b", "community_undo_$c", "media_deleted_$d"]
    for name in names:

        async def run(name: str = name) -> None:
            runs.append(name)

        tasks.later(name, 0, run)
    assert [c.desc for c in api.delayed_calls] == [
        "usir_community",
        "usir_community",
        "usir_community_undo",
        "usir_media_deleted",
    ]
    api.advance(0)
    assert runs == names  # each is a task of its own all the same
