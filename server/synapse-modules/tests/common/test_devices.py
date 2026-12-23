# SPDX-License-Identifier: AGPL-3.0-only
"""What this server remembers of other servers' devices (``common.devices``). On two real
servers: tests/e2e/wp1/dm_rules.py."""

from __future__ import annotations

import inspect
from collections.abc import Collection
from types import SimpleNamespace
from typing import Any

import pytest
from synapse.storage.databases.main.devices import DeviceWorkerStore

from usir_synapse.common.devices import recheck_devices
from usir_synapse.common.testing import FakeModuleApi, resolve

ANN = "@ann:hs1.usir.test"
CAT = "@cat:hs2.usir.test"
DAN = "@dan:hs2.usir.test"


class Store:
    def __init__(self, current: set[str]) -> None:
        self.current = current
        self.asked: list[Any] = []

    async def get_users_whose_devices_are_cached(self, user_ids: Collection[str]) -> set[str]:
        self.asked.append(sorted(user_ids))
        return self.current & set(user_ids)

    async def mark_remote_users_device_caches_as_stale(self, user_ids: Collection[str]) -> None:
        self.asked.append(("stale", sorted(user_ids)))


@pytest.mark.parametrize(
    ("people", "asked"),
    [
        ([ANN, CAT], [[CAT], ("stale", [CAT])]),
        # Synapse asks for DAN's devices anyway; a mark would have it ask all by itself,
        # for any account that another server comes up with.
        ([CAT, DAN], [[CAT, DAN], ("stale", [CAT])]),
        ([DAN], [[DAN]]),
        ([ANN], []),
        ([], []),
    ],
)
def test_only_lists_taken_for_current_are_rechecked(people: list[str], asked: list[Any]) -> None:
    api: Any = FakeModuleApi("hs1.usir.test")
    store = Store({ANN, CAT})
    api._hs = SimpleNamespace(get_datastores=lambda: SimpleNamespace(main=store))
    resolve(recheck_devices(api, people))
    assert store.asked == asked


@pytest.mark.parametrize("name", [n for n in vars(Store) if not n.startswith("_")])
def test_synapse_still_has_what_it_uses(name: str) -> None:
    """Neither is part of the module API, and only the nightly tests run them for real."""
    ours, synapses = getattr(Store, name), getattr(DeviceWorkerStore, name)
    assert inspect.iscoroutinefunction(synapses)
    assert list(inspect.signature(synapses).parameters) == list(inspect.signature(ours).parameters)
