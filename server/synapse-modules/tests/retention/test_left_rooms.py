# SPDX-License-Identifier: AGPL-3.0-only
"""Rooms that nobody of this server is in any more go as a whole: private chats that were
deleted, and requests that were declined or taken back. On simulated servers;
``test_synapse_left_rooms`` does it in a real Synapse, and ``tests/e2e/wp2`` on two servers."""

from __future__ import annotations

import pytest
from wp2_fakes import FakeEvent, Server, start_server

from usir_synapse.common.testing import resolve
from usir_synapse.retention import Retention
from usir_synapse.retention.hours import HOUR_MS
from usir_synapse.retention.policy import DAY_MS

HS1 = "hs1.usir.test"
HS2 = "hs2.usir.test"
ANN = f"@ann:{HS1}"
BOB = f"@bob:{HS1}"
CAT = f"@cat:{HS2}"
SERVICE = f"@usir-service:{HS2}"
#: A room of another server, by its ID there.
THERE = "!there"


def start() -> Server:
    return start_server(HS1, subpackages=("community", "retention"))


def retention(server: Server) -> Retention:
    part: Retention = server.part("retention")
    return part


def is_here(user_id: str) -> bool:
    return user_id.endswith(f":{HS1}")


def member(server: Server, room_id: str, sender: str, target: str, membership: str) -> FakeEvent:
    if is_here(sender):
        change = server.api.update_room_membership(sender, target, room_id, membership)
        event: FakeEvent = resolve(change)
        return event
    return server.api.remote(sender, target, room_id, membership)


def ask(server: Server, sender: str, target: str) -> str:
    """Somebody of this server asks for a private chat."""
    room_id, _ = resolve(server.api.create_room(sender, {"room_version": "12"}))
    member(server, room_id, sender, target, "invite")
    return str(room_id)


def chat(server: Server, one: str, other: str) -> str:
    room_id = ask(server, one, other)
    member(server, room_id, other, other, "join")
    return room_id


def leave(server: Server, room_id: str, *user_ids: str) -> None:
    for user_id in user_ids:
        member(server, room_id, user_id, user_id, "leave")


def deleted(server: Server, days: int) -> list[str]:
    """What goes in so many days, with a round on each of them."""
    before = len(server.api.deleted_rooms)
    stats = []
    for _ in range(days):
        server.api.clock.advance(DAY_MS)
        stats.append(resolve(retention(server).round()))
    gone = server.api.deleted_rooms[before:]
    assert (sum(s.left for s in stats), sum(s.failed for s in stats)) == (len(gone), 0)
    return gone


def hours(server: Server) -> set[str]:
    """The rooms of which the database still says that something happened in them."""
    return set(resolve(retention(server).store.oldest_hours()))


# -- private chats -----------------------------------------------------------------------


def test_a_private_chat_goes_90_days_after_the_last_user_of_this_server_left() -> None:
    server = start()
    dm = chat(server, ANN, BOB)
    assert deleted(server, 100) == []
    leave(server, dm, ANN)
    assert deleted(server, 100) == []  # it is still @bob's
    leave(server, dm, BOB)
    assert deleted(server, 89) == []
    assert deleted(server, 1) == [dm]
    assert dm not in server.api.rooms


def test_nor_does_it_stay_for_somebody_of_another_server() -> None:
    server = start()
    dm = chat(server, BOB, CAT)
    leave(server, dm, BOB)
    assert deleted(server, 89) == []
    assert deleted(server, 1) == [dm]


def test_a_chat_that_somebody_is_asked_into_again_or_comes_back_to_stays() -> None:
    server = start()
    dm = chat(server, BOB, CAT)
    leave(server, dm, BOB)
    assert deleted(server, 89) == []
    server.api.outside(CAT, BOB, dm, "invite")
    assert deleted(server, 100) == []
    server.api.join_copy(BOB, dm)
    assert deleted(server, 100) == []
    leave(server, dm, BOB)
    assert deleted(server, 89) == []
    assert deleted(server, 1) == [dm]


def test_who_was_put_out_is_out_as_well() -> None:
    server = start()
    dm = chat(server, ANN, CAT)
    server.api.room(dm).creator = CAT  # it began there
    ban = member(server, dm, CAT, ANN, "ban")
    ban.origin_server_ts = 0  # goes by the clock of the other server
    assert deleted(server, 89) == []
    assert deleted(server, 1) == [dm]


# -- requests ----------------------------------------------------------------------------


@pytest.mark.parametrize("ended_by", [BOB, CAT])
def test_a_request_from_another_server_goes_90_days_after_it_ended(ended_by: str) -> None:
    """Declined or taken back: all that is here is an invitation, and Synapse lists no such
    room."""
    server = start()
    server.api.outside(CAT, BOB, THERE, "invite")
    assert deleted(server, 100) == []  # it waits for an answer
    server.api.outside(ended_by, BOB, THERE, "leave")
    assert deleted(server, 89) == []
    assert THERE in hours(server)
    assert deleted(server, 1) == [THERE]
    assert (hours(server), server.api.stored_events) == (set(), {})


@pytest.mark.parametrize("target", [ANN, CAT])
def test_a_request_of_this_server_goes_90_days_after_nobody_here_is_in_it(target: str) -> None:
    server = start()
    room_id = ask(server, BOB, target)
    member(server, room_id, BOB, target, "kick")  # taken back
    leave(server, room_id, BOB)
    assert deleted(server, 89) == []
    assert deleted(server, 1) == [room_id]


def test_what_became_of_an_application_to_a_community_stays() -> None:
    """A phone that was off learns from nothing else that it was refused."""
    server = start()
    server.api.outside(BOB, BOB, THERE, "knock", creator=SERVICE)
    server.api.outside(SERVICE, BOB, THERE, "leave")
    server.api.outside(SERVICE, ANN, "!other", "invite")
    server.api.outside(ANN, ANN, "!other", "leave")
    kept = dict(server.api.stored_events)
    assert deleted(server, 100) == []
    assert server.api.stored_events == kept
    assert hours(server) == set()  # nothing comes due there


# -- the rooms of communities ---------------------------------------------------------------


def test_a_community_that_nobody_here_is_in_stays() -> None:
    """Whose files are here, and which may be dissolved one day (``copies``)."""
    elsewhere = start_server(HS2)
    space = elsewhere.create_community("cat")
    server = start()
    server.api.copy_rooms(elsewhere.api, [space])
    server.api.join_copy(BOB, space)
    leave(server, space, BOB)
    assert resolve(retention(server).store.copies()) == {}  # it was not written down
    assert deleted(server, 100) == []


# -- the round ------------------------------------------------------------------------------


def test_one_round_a_day_looks_for_them() -> None:
    server = start()
    dm = chat(server, BOB, CAT)
    leave(server, dm, BOB)
    server.api.outside(CAT, ANN, THERE, "invite")
    server.api.outside(ANN, ANN, THERE, "leave")
    server.api.clock.advance(DAY_MS // 2)
    assert deleted(server, 89) == []
    part = retention(server)
    for _ in range(23):  # for half of them the 90 days are over
        server.api.clock.advance(HOUR_MS)
        assert resolve(part.round()).left == 0
    server.api.clock.advance(HOUR_MS)
    assert resolve(part.round()).left == 2
    assert sorted(server.api.deleted_rooms) == sorted([dm, THERE])


def test_a_room_that_could_not_be_deleted_is_tried_again() -> None:
    server = start()
    dm = chat(server, ANN, BOB)
    leave(server, dm, ANN, BOB)
    assert deleted(server, 89) == []
    server.api._hs.pagination.failures.append(RuntimeError("the database went away"))
    server.api.clock.advance(DAY_MS)
    stats = resolve(retention(server).round())
    assert (stats.left, stats.failed, server.api.deleted_rooms) == (0, 1, [])
    assert deleted(server, 1) == [dm]


def test_nothing_is_left_of_a_new_request_that_was_not_stored_after_all() -> None:
    """The module sees an event before Synapse stores it."""
    server = start()
    event = server.api.outside(CAT, BOB, THERE, "invite")
    del server.api.stored_events[event.event_id]
    resolve(retention(server).round())
    assert hours(server) == {THERE}  # it may be on its way
    assert deleted(server, 2) == []
    assert hours(server) == set()
