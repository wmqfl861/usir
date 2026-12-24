# SPDX-License-Identifier: AGPL-3.0-only
"""Tunable values: retention, limits, registration switches, captcha difficulty, ...

Each sub-package defines its tunables at set-up with a key ``<sub>.<name>``, a type, a
default and optional bounds. A deployment can override defaults in the module config
(``tunables:``); the admin API (``PATCH /_usir/admin/v1/config``, WP1) changes them at
run time. A change is validated as a whole, stored in ``usir_common_tunables`` and takes
effect at once, without a restart: readers call ``get`` every time instead of caching,
or subscribe with ``on_change``.

Two kinds are kept from being changed too easily, as whoever holds a session of the back
end can change every other one, and so can a slip of the operator's:

- ``lowering_deletes``: how long something is kept. A lower value deletes what is older,
  which cannot be undone, so it takes effect only ``LOWER_WAIT_DAYS`` after the change; until
  then ``get`` answers the value before, and setting that value again takes the change
  back. A higher value takes effect at once.
- ``tests_only``: the admin API neither lists it nor changes it.

What the module config says takes effect at the start: that is changed on the server.

The first version runs in one process, so the in-memory copy is the truth after
start-up. A multi-process deployment needs to re-read on change (a later step).
"""

from __future__ import annotations

import json
import logging
import re
from collections.abc import Awaitable, Callable, Mapping
from dataclasses import dataclass
from typing import Any

from usir_synapse.common.migrations import DatabaseRunner

logger = logging.getLogger(__name__)

#: How long a lower value of a ``lowering_deletes`` tunable waits before it takes effect.
#: Longer than a session of the back end lasts, and long enough for someone to notice.
LOWER_WAIT_DAYS = 7
LOWER_WAIT_MS = LOWER_WAIT_DAYS * 86_400_000
KEY_RE = re.compile(r"(?P<sub>[a-z]+)\.[a-z][a-z0-9_]*")
Value = bool | int | float | str
ChangeListener = Callable[[str, Value], Awaitable[None] | None]


class TunableError(ValueError):
    pass


@dataclass(frozen=True)
class Tunable:
    key: str
    default: Value
    doc: str
    minimum: int | float | None = None
    maximum: int | float | None = None
    choices: tuple[str, ...] | None = None
    #: How long something is kept: a lower value waits (see above).
    lowering_deletes: bool = False
    #: The admin API neither lists it nor changes it.
    tests_only: bool = False

    @property
    def kind(self) -> type:
        return type(self.default)

    def validate(self, value: Any) -> Value:
        """The value if it fits this tunable, else ``TunableError``."""
        kind = self.kind
        ok = isinstance(value, kind) and not (kind is not bool and isinstance(value, bool))
        if kind is float and isinstance(value, int) and not isinstance(value, bool):
            value, ok = float(value), True
        if not ok:
            raise TunableError(f"{self.key} must be a {kind.__name__}")
        if self.minimum is not None and value < self.minimum:
            raise TunableError(f"{self.key} must be at least {self.minimum}")
        if self.maximum is not None and value > self.maximum:
            raise TunableError(f"{self.key} must be at most {self.maximum}")
        if self.choices is not None and value not in self.choices:
            raise TunableError(f"{self.key} must be one of {list(self.choices)}")
        return value


@dataclass(frozen=True)
class Before:
    """What counts until a lower value takes effect."""

    value: Value
    until_ts: int


class Tunables:
    def __init__(self, db: DatabaseRunner, clock_ms: Callable[[], int]) -> None:
        self._db = db
        self._clock_ms = clock_ms
        self._defined: dict[str, Tunable] = {}
        self._values: dict[str, Value] = {}
        self._before: dict[str, Before] = {}
        self._overrides: dict[str, Any] = {}
        self._listeners: dict[str, list[ChangeListener]] = {}
        self._loaded = False

    def define(
        self,
        key: str,
        default: Value,
        *,
        doc: str,
        minimum: int | float | None = None,
        maximum: int | float | None = None,
        choices: tuple[str, ...] | None = None,
        lowering_deletes: bool = False,
        tests_only: bool = False,
    ) -> Tunable:
        """Declare a tunable. Called by the owning sub-package during set-up."""
        if not KEY_RE.fullmatch(key):
            raise TunableError(f"tunable key {key!r} must look like '<sub>.<name>'")
        if key in self._defined:
            raise TunableError(f"tunable {key} is defined twice")
        if self._loaded:
            raise TunableError(f"tunable {key} defined after start-up")
        if not isinstance(default, bool | int | float | str):
            raise TunableError(f"{key}: default must be a bool, int, float or str")
        if lowering_deletes and isinstance(default, bool | str):
            raise TunableError(f"{key}: only a number can be lowered")
        tunable = Tunable(
            key, default, doc, minimum, maximum, choices, lowering_deletes, tests_only
        )
        tunable.validate(default)
        self._defined[key] = tunable
        self._values[key] = default
        return tunable

    def set_config_overrides(self, overrides: Mapping[str, Any]) -> None:
        """Defaults from the module config, applied (and checked) by ``load``."""
        self._overrides = dict(overrides)

    def get(self, key: str) -> Value:
        """The value in effect."""
        before = self._waiting(key)
        if before is not None:
            return before.value
        try:
            return self._values[key]
        except KeyError:
            raise TunableError(f"tunable {key} is not defined") from None

    def coming(self, key: str) -> tuple[Value, int] | None:
        """The lower value that does not count yet, and when it takes effect."""
        before = self._waiting(key)
        return None if before is None else (self._values[key], before.until_ts)

    def _waiting(self, key: str) -> Before | None:
        before = self._before.get(key)
        if before is not None and self._clock_ms() >= before.until_ts:
            self._before.pop(key, None)
            return None
        return before

    def definitions(self) -> list[Tunable]:
        return sorted(self._defined.values(), key=lambda t: t.key)

    def snapshot(self) -> dict[str, Value]:
        """The values in effect."""
        return {key: self.get(key) for key in sorted(self._values)}

    def on_change(self, key: str, listener: ChangeListener) -> None:
        tunable = self._defined.get(key)
        if tunable is None:
            raise TunableError(f"tunable {key} is not defined")
        if tunable.lowering_deletes:
            raise TunableError(f"tunable {key} may change later than it was set: use get")
        self._listeners.setdefault(key, []).append(listener)

    async def load(self) -> None:
        """At start-up, after every sub-package defined its tunables: config, then stored values."""
        for key, value in self._overrides.items():
            if key not in self._defined:
                raise TunableError(f"module config sets unknown tunable {key}")
            self._values[key] = self._defined[key].validate(value)
        rows = await self._db.run_db_interaction("usir_tunables_load", _load_txn)
        for key, raw, before, until_ts in rows:
            tunable = self._defined.get(key)
            if tunable is None:
                logger.warning("ignoring stored value of unknown tunable %s", key)
                continue
            try:
                self._values[key] = tunable.validate(json.loads(raw))
                if before is not None and until_ts is not None:
                    self._before[key] = Before(tunable.validate(json.loads(before)), until_ts)
            except (TunableError, ValueError):
                logger.error(
                    "stored value of tunable %s is invalid, keeping %r", key, self._values[key]
                )
            if tunable.tests_only:
                logger.warning("tunable %s is for tests, and is %r here", key, self._values[key])
        self._loaded = True

    def check(self, changes: Mapping[str, Any]) -> dict[str, Value]:
        """The values that ``update`` would set, or ``TunableError``."""
        checked: dict[str, Value] = {}
        for key, value in changes.items():
            tunable = self._defined.get(key)
            if tunable is None:
                raise TunableError(f"tunable {key} is not defined")
            if tunable.tests_only:
                raise TunableError(f"{key} is for tests: only the module config sets it")
            checked[key] = tunable.validate(value)
        return checked

    async def update(self, changes: Mapping[str, Any]) -> dict[str, Value]:
        """Validate every change first, then store and apply them all. Returns the values set,
        of which a lower one may take effect later (``coming``)."""
        checked = self.check(changes)
        now = self._clock_ms()
        waits = {key: self._wait_for(key, value, now) for key, value in checked.items()}
        rows = [_row(key, value, waits[key], now) for key, value in checked.items()]
        await self._db.run_db_interaction("usir_tunables_update", _update_txn, rows)
        for key, value in checked.items():
            self._values[key] = value
            before = waits[key]
            if before is None:
                self._before.pop(key, None)
            else:
                self._before[key] = before
        for key, value in checked.items():
            for listener in self._listeners.get(key, []):
                try:
                    result = listener(key, value)
                    if result is not None:
                        await result
                except Exception:
                    logger.exception("listener of tunable %s failed", key)
        return {key: self._values[key] for key in checked}

    def _wait_for(self, key: str, value: Value, now: int) -> Before | None:
        """What counts until ``value`` does; None when it takes effect at once."""
        current = self.get(key)
        # Numbers only, see ``define``.
        if not self._defined[key].lowering_deletes or value >= current:  # type: ignore[operator]
            return None
        waiting = self._waiting(key)
        if waiting is not None and value == self._values[key]:
            return waiting  # set once more: it does not start to wait again
        return Before(current, now + LOWER_WAIT_MS)


_Row = tuple[str, str, int, str | None, int | None]


def _row(key: str, value: Value, before: Before | None, now: int) -> _Row:
    if before is None:
        return key, json.dumps(value), now, None, None
    return key, json.dumps(value), now, json.dumps(before.value), before.until_ts


def _load_txn(txn: Any) -> list[tuple[str, str, str | None, int | None]]:
    txn.execute("SELECT name, value, before_value, before_until_ts FROM usir_common_tunables")
    return [
        (str(name), str(value), before, None if until_ts is None else int(until_ts))
        for name, value, before, until_ts in txn.fetchall()
    ]


def _update_txn(txn: Any, rows: list[_Row]) -> None:
    for row in rows:
        txn.execute(
            "INSERT INTO usir_common_tunables"
            " (name, value, updated_ts, before_value, before_until_ts) VALUES (?, ?, ?, ?, ?)"
            " ON CONFLICT (name) DO UPDATE SET value = excluded.value,"
            " updated_ts = excluded.updated_ts, before_value = excluded.before_value,"
            " before_until_ts = excluded.before_until_ts",
            row,
        )
