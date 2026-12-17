# SPDX-License-Identifier: AGPL-3.0-only
"""Tunable values: definition, config defaults, stored values, run-time changes."""

from __future__ import annotations

import json
from typing import Any

import pytest

from usir_synapse.common.migrations import migrate, package_migrations
from usir_synapse.common.testing import FakeModuleApi, resolve
from usir_synapse.common.tunables import Tunable, TunableError, Tunables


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
