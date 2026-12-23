# SPDX-License-Identifier: AGPL-3.0-only
"""Whoever comes into a community from another server has their devices asked for anew. Between
two servers: tests/e2e/wp2/test_federation.py."""

from __future__ import annotations

import pytest
from test_departures import CAT, HS2, SERVICE, in_a_community_elsewhere
from test_reconciler import channels
from wp2_fakes import MEMBER, FakeStore, Server, start_server

from usir_synapse.common.testing import resolve

HS3 = "hs3.usir.test"
RITA, TOM = f"@rita:{HS2}", f"@tom:{HS3}"


def lists(server: Server, *people: str) -> FakeStore:
    """The server takes what it knows of these people's devices for current."""
    store: FakeStore = server.api._hs.get_datastores().main
    store.devices_known = set(people)
    return store


def test_a_new_member_of_a_community_here_is_asked_about() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    store = lists(server, RITA, TOM)
    server.api.remote(RITA, RITA, space_id, "join")
    assert store.devices_known == {TOM}
    server.settle()
    # In the channels it is the same person again.
    store.devices_known.add(RITA)
    for room_id in channels(server, space_id).values():
        server.api.remote(RITA, RITA, room_id, "join")
    server.settle()
    assert store.devices_known == {RITA, TOM}


def test_a_new_member_of_a_community_elsewhere_is_asked_about() -> None:
    server = start_server()
    space_id, rooms = in_a_community_elsewhere(server, CAT)
    store = lists(server, RITA, TOM)
    server.api.remote(TOM, TOM, space_id, "join")  # neither of this server nor of that one
    assert store.devices_known == {RITA}
    store.devices_known.add(TOM)
    for room_id in rooms:
        server.api.remote(TOM, TOM, room_id, "join")
    assert store.devices_known == {RITA, TOM}


@pytest.mark.parametrize("action", ["invite", "leave", "kick"])
def test_only_a_join_counts(action: str) -> None:
    """Whom another server invites has not signed anything: the server of whoever is invited
    would be asked about people it never heard of."""
    server = start_server()
    space_id, _ = in_a_community_elsewhere(server, CAT)
    if action != "invite":
        server.api.remote(RITA, RITA, space_id, "join")
    store = lists(server, RITA)
    server.api.remote(RITA if action == "leave" else SERVICE, RITA, space_id, action)
    assert store.devices_known == {RITA}


def test_other_rooms_are_left_to_others() -> None:
    server = start_server()
    server.api.login("cat")
    room_id, _ = resolve(server.api.create_room(CAT, {"room_version": "12"}))
    resolve(server.api.update_room_membership(CAT, RITA, room_id, "invite"))
    store = lists(server, RITA)
    server.api.remote(RITA, RITA, room_id, "join")
    assert store.devices_known == {RITA}


def test_a_join_is_followed_even_if_nobody_can_be_asked(caplog: pytest.LogCaptureFixture) -> None:
    server = start_server()
    space_id = server.create_community("owner")

    async def fails(user_ids: object) -> set[str]:
        raise RuntimeError(f"the database went away: {RITA}")

    lists(server).get_users_whose_devices_are_cached = fails  # type: ignore[method-assign]
    server.api.remote(RITA, RITA, space_id, "join")
    server.settle()
    for room_id in channels(server, space_id).values():
        member = server.api.room(room_id).state[(MEMBER, RITA)]
        assert member.content["membership"] == "invite"
    [record] = [r for r in caplog.records if "asked for anew" in r.getMessage()]
    assert RITA not in record.getMessage() and not record.exc_info
