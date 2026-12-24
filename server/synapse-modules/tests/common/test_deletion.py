# SPDX-License-Identifier: AGPL-3.0-only
"""Rooms deleted with their members. ``tests/community`` runs it on a real Synapse, and
``tests/e2e/wp2`` on two servers."""

from __future__ import annotations

from types import SimpleNamespace
from typing import Any

import pytest

from usir_synapse.common.deletion import delete_room
from usir_synapse.common.testing import FakeModuleApi, resolve

ANN = "@ann:hs1.usir.test"
CAT = "@cat:hs2.usir.test"
DAN = "@dan:hs2.usir.test"


class FakeSynapse:
    """The store and the handler that ``delete_room`` uses."""

    def __init__(self, rooms: dict[str, list[str]]) -> None:
        self.rooms = rooms
        #: Who came into each room, which a purge does not touch.
        self.log = {room_id: list(users) for room_id, users in rooms.items()}
        self.unsubscribed: set[str] = set()
        self.failure: Exception | None = None
        self.db_pool = SimpleNamespace(simple_delete=self._simple_delete)

    async def _simple_delete(self, table: str, keyvalues: dict[str, str], desc: str) -> int:
        assert table == "current_state_delta_stream" and set(keyvalues) == {"room_id"}
        return len(self.log.pop(keyvalues["room_id"], []))

    async def get_users_in_room(self, room_id: str) -> list[str]:
        return self.rooms.get(room_id, [])

    async def purge_room(self, room_id: str, force: bool) -> None:
        assert force  # with members in it, Synapse refuses otherwise
        if self.failure is not None:
            raise self.failure
        self.rooms.pop(room_id, None)

    async def handle_potentially_left_users(self, user_ids: set[str]) -> None:
        self.unsubscribed |= user_ids - {user for users in self.rooms.values() for user in users}


def start(rooms: dict[str, list[str]]) -> tuple[Any, FakeSynapse]:
    api = FakeModuleApi("hs1.usir.test")
    synapse = FakeSynapse(rooms)
    api._hs = SimpleNamespace(
        get_datastores=lambda: SimpleNamespace(main=synapse),
        get_pagination_handler=lambda: synapse,
    )
    return api, synapse


def test_a_room_goes_with_its_members_and_new_devices_of_strangers_are_no_longer_missed() -> None:
    api, synapse = start({"!over": [ANN, CAT, DAN], "!dm": [ANN, DAN]})
    resolve(delete_room(api, "!over"))
    assert synapse.rooms == {"!dm": [ANN, DAN]}
    # Synapse asks for the devices of @cat anew; @dan's server still tells it about them.
    assert synapse.unsubscribed == {CAT}
    resolve(delete_room(api, "!over"))  # it is gone already


def test_the_log_of_who_came_and_went_goes_too_and_first() -> None:
    """Nobody asks for the deletion again once the room is gone."""
    api, synapse = start({"!over": [ANN, CAT], "!dm": [ANN, DAN]})
    synapse.failure = RuntimeError("database gone")
    with pytest.raises(RuntimeError):
        resolve(delete_room(api, "!over"))
    assert "!over" in synapse.rooms
    assert synapse.log == {"!dm": [ANN, DAN]}


def test_what_synapse_says_of_a_failed_deletion_gets_through() -> None:
    api, synapse = start({"!over": [ANN, CAT]})
    synapse.failure = RuntimeError("database gone")
    with pytest.raises(RuntimeError):
        resolve(delete_room(api, "!over"))
    assert synapse.unsubscribed == set()
