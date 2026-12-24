# SPDX-License-Identifier: AGPL-3.0-only
"""Tunable values: definition, config defaults, stored values, run-time changes."""

from __future__ import annotations

import json
from typing import Any

import pytest

from tests.restores import after_restore
from usir_synapse.common.migrations import migrate, package_migrations
from usir_synapse.common.testing import FakeModuleApi, resolve
from usir_synapse.common.tunables import LOWER_WAIT_MS, Tunable, TunableError, Tunables


@pytest.fixture
def api() -> FakeModuleApi:
    api = FakeModuleApi()
    resolve(migrate(api, package_migrations()))
    return api


def make(api: FakeModuleApi) -> Tunables:
    tunables = Tunables(api, api.get_current_time_msec)
    tunables.define("retention.days", 30, doc="days kept", minimum=1, maximum=365)
    tunables.define("auth.captcha", "low", doc="difficulty", choices=("low", "high"))
    tunables.define("auth.invite_only", False, doc="invite codes required")
    tunables.define("media.ratio", 0.5, doc="a fraction", minimum=0.0, maximum=1.0)
    return tunables


def stored(api: FakeModuleApi) -> dict[str, Any]:
    rows = api.db.query("SELECT name, value FROM usir_common_tunables")
    return {name: json.loads(value) for name, value in rows}


@pytest.mark.parametrize(
    ("kwargs", "message"),
    [
        ({"key": "days", "default": 1}, "must look like"),
        ({"key": "Retention.days", "default": 1}, "must look like"),
        ({"key": "retention.Days", "default": 1}, "must look like"),
        ({"key": "retention.days\n", "default": 1}, "must look like"),
        ({"key": "retention.days", "default": [1]}, "default must be"),
        ({"key": "retention.days", "default": 0, "minimum": 1}, "at least 1"),
        ({"key": "retention.days", "default": "x", "choices": ("a",)}, "one of"),
        ({"key": "retention.on", "default": True, "lowering_deletes": True}, "only a number"),
        ({"key": "retention.how", "default": "x", "lowering_deletes": True}, "only a number"),
    ],
)
def test_bad_definitions(api: FakeModuleApi, kwargs: dict[str, Any], message: str) -> None:
    tunables = Tunables(api, api.get_current_time_msec)
    with pytest.raises(TunableError, match=message):
        tunables.define(doc="x", **kwargs)


def test_defined_once_and_before_start(api: FakeModuleApi) -> None:
    tunables = make(api)
    with pytest.raises(TunableError, match="twice"):
        tunables.define("retention.days", 1, doc="again")
    resolve(tunables.load())
    with pytest.raises(TunableError, match="after start-up"):
        tunables.define("retention.later", 1, doc="late")


@pytest.mark.parametrize(
    ("default", "value", "ok"),
    [
        (1, 2, True),
        (1, True, False),  # a bool is not an int here
        (1, 2.0, False),
        (False, True, True),
        (False, 1, False),
        (0.5, 1, True),  # an int is fine for a float
        (0.5, True, False),
        ("a", "b", True),
        ("a", 1, False),
    ],
)
def test_types_are_strict(default: Any, value: Any, ok: bool) -> None:
    tunable = Tunable("x.y", default, "doc")
    if ok:
        assert tunable.validate(value) == value
    else:
        with pytest.raises(TunableError):
            tunable.validate(value)


def test_defaults_then_config_then_stored_values(api: FakeModuleApi) -> None:
    api.db.query(
        "INSERT INTO usir_common_tunables (name, value, updated_ts) VALUES (?, ?, 0)",
        ("retention.days", "90"),
    )
    tunables = make(api)
    assert tunables.get("retention.days") == 30
    tunables.set_config_overrides({"retention.days": 60, "auth.captcha": "high"})
    resolve(tunables.load())
    assert tunables.get("retention.days") == 90  # changed at run time, so stored
    assert tunables.get("auth.captcha") == "high"
    assert tunables.get("auth.invite_only") is False
    assert list(tunables.snapshot()) == sorted(tunables.snapshot())
    assert [t.key for t in tunables.definitions()] == sorted(tunables.snapshot())


@pytest.mark.parametrize(
    ("overrides", "message"),
    [({"retention.nope": 1}, "unknown tunable"), ({"retention.days": 0}, "at least 1")],
)
def test_bad_config_stops_the_start(
    api: FakeModuleApi, overrides: dict[str, Any], message: str
) -> None:
    tunables = make(api)
    tunables.set_config_overrides(overrides)
    with pytest.raises(TunableError, match=message):
        resolve(tunables.load())


def test_bad_stored_values_are_skipped(
    api: FakeModuleApi, caplog: pytest.LogCaptureFixture
) -> None:
    for name, value in (("retention.days", "0"), ("auth.captcha", "not json"), ("old.gone", "1")):
        api.db.query(
            "INSERT INTO usir_common_tunables (name, value, updated_ts) VALUES (?, ?, 0)",
            (name, value),
        )
    tunables = make(api)
    resolve(tunables.load())
    assert tunables.get("retention.days") == 30
    assert tunables.get("auth.captcha") == "low"
    assert "old.gone" in caplog.text


def test_updates_are_checked_as_a_whole(api: FakeModuleApi) -> None:
    tunables = make(api)
    resolve(tunables.load())
    with pytest.raises(TunableError, match="at most 365"):
        resolve(tunables.update({"auth.captcha": "high", "retention.days": 400}))
    assert tunables.get("auth.captcha") == "low"
    assert stored(api) == {}
    with pytest.raises(TunableError, match="not defined"):
        resolve(tunables.update({"retention.nope": 1}))


def test_updates_take_effect_and_notify(
    api: FakeModuleApi, caplog: pytest.LogCaptureFixture
) -> None:
    tunables = make(api)
    resolve(tunables.load())
    heard: list[tuple[str, Any]] = []

    def sync_listener(key: str, value: Any) -> None:
        heard.append((key, value))

    async def async_listener(key: str, value: Any) -> None:
        heard.append(("async", value))

    def broken(key: str, value: Any) -> None:
        raise RuntimeError("listener bug")

    tunables.on_change("retention.days", broken)
    tunables.on_change("retention.days", sync_listener)
    tunables.on_change("retention.days", async_listener)
    api.clock.advance(5)
    result = resolve(tunables.update({"retention.days": 7, "media.ratio": 1}))
    assert result == {"retention.days": 7, "media.ratio": 1.0}
    assert tunables.get("retention.days") == 7
    assert heard == [("retention.days", 7), ("async", 7)]
    assert "listener of tunable retention.days failed" in caplog.text
    assert stored(api) == {"retention.days": 7, "media.ratio": 1.0}
    updated = api.db.query("SELECT DISTINCT updated_ts FROM usir_common_tunables")
    assert updated == [(api.clock.now_ms,)]

    again = make(api)  # a restart reads the stored values
    resolve(again.load())
    assert again.get("retention.days") == 7
    with pytest.raises(TunableError):
        again.on_change("retention.nope", sync_listener)
    with pytest.raises(TunableError):
        again.get("retention.nope")


# -- how long something is kept: a lower value waits -------------------------------------


def kept(api: FakeModuleApi, **config: Any) -> Tunables:
    """Loaded, with one tunable of which a lower value deletes something."""
    tunables = make(api)
    tunables.define("media.days", 90, doc="kept", minimum=1, maximum=365, lowering_deletes=True)
    tunables.set_config_overrides({f"media.{name}": value for name, value in config.items()})
    resolve(tunables.load())
    return tunables


def test_a_lower_value_that_deletes_something_waits_a_week(api: FakeModuleApi) -> None:
    tunables = kept(api)
    changed = api.clock.now_ms
    assert resolve(tunables.update({"media.days": 30, "retention.days": 3})) == {
        "media.days": 30,
        "retention.days": 3,
    }
    assert tunables.get("retention.days") == 3  # deletes nothing: at once
    assert tunables.coming("retention.days") is None
    for loaded in (tunables, kept(api)):  # a restart in between changes nothing
        assert loaded.get("media.days") == loaded.snapshot()["media.days"] == 90
        assert loaded.coming("media.days") == (30, changed + LOWER_WAIT_MS)
    api.clock.advance(LOWER_WAIT_MS - 1)
    assert tunables.get("media.days") == 90
    api.clock.advance(1)
    for loaded in (tunables, kept(api)):
        assert loaded.get("media.days") == loaded.snapshot()["media.days"] == 30
        assert loaded.coming("media.days") is None


def test_a_higher_value_counts_at_once_and_so_does_taking_a_lower_one_back(
    api: FakeModuleApi,
) -> None:
    tunables = kept(api)
    resolve(tunables.update({"media.days": 120}))
    assert (tunables.get("media.days"), tunables.coming("media.days")) == (120, None)
    resolve(tunables.update({"media.days": 30}))
    resolve(tunables.update({"media.days": 120}))
    api.clock.advance(LOWER_WAIT_MS)
    for loaded in (tunables, kept(api)):
        assert (loaded.get("media.days"), loaded.coming("media.days")) == (120, None)


def test_another_lower_value_waits_from_when_it_was_set(api: FakeModuleApi) -> None:
    """However many changes it takes: nothing goes sooner than a week after the last one."""
    tunables = kept(api)
    resolve(tunables.update({"media.days": 30}))
    api.clock.advance(LOWER_WAIT_MS - 1)
    resolve(tunables.update({"media.days": 30}))  # the same once more: no new wait
    assert tunables.coming("media.days") == (30, api.clock.now_ms + 1)
    for value in (60, 1):  # below what counts, above and below what was to come
        resolve(tunables.update({"media.days": value}))
        assert tunables.get("media.days") == 90
        assert tunables.coming("media.days") == (value, api.clock.now_ms + LOWER_WAIT_MS)
    api.clock.advance(1)
    assert tunables.get("media.days") == 90


@pytest.mark.parametrize("counted", [False, True])
def test_after_a_restore_a_lower_value_waits_anew(api: FakeModuleApi, counted: bool) -> None:
    """It may have been taken back since the backup, unless it counted by then."""
    resolve(kept(api).update({"media.days": 30}))
    api.clock.advance(LOWER_WAIT_MS - 1 + counted)
    api.db.query("CREATE TABLE events (stream_ordering BIGINT, received_ts BIGINT)")
    for number, received_ts in enumerate([api.clock.now_ms - 5, api.clock.now_ms]):
        api.db.query("INSERT INTO events VALUES (?, ?)", (number, received_ts))
    api.clock.advance(LOWER_WAIT_MS)
    after_restore(api.db, "usir_common_tunables", api.clock.now_ms)
    restored = kept(api)
    assert restored.get("media.days") == (30 if counted else 90)
    coming = None if counted else (30, api.clock.now_ms + LOWER_WAIT_MS)
    assert restored.coming("media.days") == coming


def test_what_is_set_on_the_server_does_not_wait(api: FakeModuleApi) -> None:
    """In the module config, or in the table with the server stopped."""
    assert kept(api, days=5).get("media.days") == 5
    api.db.query(
        "INSERT INTO usir_common_tunables (name, value, updated_ts) VALUES (?, ?, 0)",
        ("media.days", "3"),
    )
    tunables = kept(api, days=5)
    assert (tunables.get("media.days"), tunables.coming("media.days")) == (3, None)


def test_nobody_is_told_of_a_change_that_may_come_later(api: FakeModuleApi) -> None:
    with pytest.raises(TunableError, match="use get"):
        kept(api).on_change("media.days", lambda key, value: None)


# -- for tests only ----------------------------------------------------------------------


def test_what_only_tests_change_is_set_on_the_server_alone(
    api: FakeModuleApi, caplog: pytest.LogCaptureFixture
) -> None:
    def load(**config: Any) -> Tunables:
        tunables = make(api)
        tunables.define("media.day_ms", 1000, doc="a day", tests_only=True)
        tunables.set_config_overrides({f"media.{name}": value for name, value in config.items()})
        resolve(tunables.load())
        return tunables

    tunables = load(day_ms=5)
    assert tunables.get("media.day_ms") == 5
    with pytest.raises(TunableError, match="only the module config"):
        resolve(tunables.update({"media.ratio": 1, "media.day_ms": 1}))
    assert (tunables.get("media.day_ms"), tunables.get("media.ratio")) == (5, 0.5)
    assert stored(api) == {}
    assert "media.day_ms" not in caplog.text
    api.db.query(
        "INSERT INTO usir_common_tunables (name, value, updated_ts) VALUES (?, ?, 0)",
        ("media.day_ms", "7"),
    )
    assert load(day_ms=5).get("media.day_ms") == 7
    assert "tunable media.day_ms is for tests, and is 7 here" in caplog.text
