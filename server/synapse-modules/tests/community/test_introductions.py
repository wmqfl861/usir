# SPDX-License-Identifier: AGPL-3.0-only
"""The server of a newcomer hears what was written while their join was on its way. Between
three servers: ``test_synapse_two_servers.py``."""

from __future__ import annotations

import pytest
from test_reconciler import OWNER, channels
from wp2_fakes import SERVICE, FakeEvent, Server, start_server

from usir_synapse.common.testing import resolve
from usir_synapse.community.introductions import LOOKS_MS
from usir_synapse.community.matrix import JOINT

HS2, HS3 = "hs2.usir.test", "hs3.usir.test"
ANN, BOB = f"@ann:{HS2}", f"@bob:{HS3}"
SOON, LATER = LOOKS_MS


def comes_in(server: Server, user_id: str, room_id: str) -> FakeEvent:
    """Their server is not in the room yet, and asks this one for the join."""
    server.community.under_way.begin(room_id, user_id)
    return server.api.remote(user_id, user_id, room_id, "join")


def rename(server: Server, space_id: str, name: str) -> FakeEvent:
    event = {"type": "m.room.name", "state_key": "", "content": {"name": name}}
    event |= {"room_id": space_id, "sender": OWNER}
    return resolve(server.api.create_and_send_event_into_room(event))


def sent_again(server: Server) -> list[tuple[str, FakeEvent]]:
    """What servers were sent once more since the last time this was asked."""
    sender = server.api._hs.federation_sender
    sent, sender.sent_again = sender.sent_again, []
    return sent


def joints(server: Server, room_id: str) -> list[FakeEvent]:
    return [event for event in server.api.room(room_id).timeline if event.type == JOINT]


@pytest.fixture
def server() -> Server:
    return start_server()


def test_the_newcomers_server_gets_what_was_written_just_after_the_join(server: Server) -> None:
    space_id = server.create_community("owner")
    server.settle()
    comes_in(server, ANN, space_id)
    renamed = rename(server, space_id, "a new name")
    server.api.advance(SOON - 1)
    assert sent_again(server) == []
    server.api.advance(1)
    assert sent_again(server) == [(HS2, renamed)]
    # It may have been slow. What is the latest by then goes back to what came before it.
    once_more = rename(server, space_id, "another name")
    server.api.advance(LATER)
    assert sent_again(server) == [(HS2, once_more)]
    server.settle()
    assert (sent_again(server), joints(server, space_id)) == ([], [])


def test_two_who_come_in_at_the_same_moment_hear_of_each_other(server: Server) -> None:
    space_id = server.create_community("owner")
    server.settle()
    first, second = comes_in(server, ANN, space_id), comes_in(server, BOB, space_id)
    second.follows = list(first.follows)
    server.api.advance(SOON)
    [joint] = joints(server, space_id)
    assert (joint.sender, set(joint.follows)) == (SERVICE, {first.event_id, second.event_id})
    assert sent_again(server) == [(HS2, joint), (HS3, joint)]
    server.api.advance(LATER)
    assert joints(server, space_id) == [joint]
    assert sent_again(server) == [(HS2, joint), (HS3, joint)]


def test_it_is_the_same_in_a_channel(server: Server) -> None:
    space_id = server.create_community("owner")
    server.settle()
    [general, *_] = channels(server, space_id).values()
    for user_id in (ANN, BOB):
        server.api.remote(user_id, user_id, space_id, "join")
    first, second = comes_in(server, ANN, general), comes_in(server, BOB, general)
    second.follows = list(first.follows)
    server.api.advance(SOON)
    assert [event.sender for event in joints(server, general)] == [SERVICE]
    assert [server_name for server_name, _ in sent_again(server)] == [HS2, HS3]


def test_nothing_is_sent_again_when_nothing_was_written(server: Server) -> None:
    space_id = server.create_community("owner")
    server.settle()
    comes_in(server, ANN, space_id)
    server.api.advance(LATER)
    assert (sent_again(server), joints(server, space_id)) == ([], [])


def test_a_server_that_is_in_the_room_already_hears_of_everything(server: Server) -> None:
    space_id = server.create_community("owner")
    server.settle()
    server.api.remote(ANN, ANN, space_id, "join")
    rename(server, space_id, "a new name")
    server.api.advance(LATER)
    assert sent_again(server) == []


def test_who_is_removed_at_once_hears_of_that(server: Server) -> None:
    """Nobody of their server is in the room then, so it is told of nothing else."""
    space_id = server.create_community("owner")
    server.settle()
    comes_in(server, ANN, space_id)
    removal = resolve(server.api.update_room_membership(OWNER, ANN, space_id, "ban"))
    rename(server, space_id, "a new name")
    server.api.advance(SOON)
    assert [(name, e.event_id) for name, e in sent_again(server)] == [(HS2, removal.event_id)]
    server.api.advance(LATER)
    assert [(name, e.event_id) for name, e in sent_again(server)] == [(HS2, removal.event_id)]


def test_who_is_removed_and_then_banned_hears_of_the_removal_first(server: Server) -> None:
    """Their server cannot take the ban without it."""
    space_id = server.create_community("owner")
    server.settle()
    comes_in(server, ANN, space_id)
    removal = resolve(server.api.update_room_membership(OWNER, ANN, space_id, "kick"))
    resolve(server.api.update_room_membership(OWNER, ANN, space_id, "ban"))
    server.api.advance(SOON)
    assert [(name, e.event_id) for name, e in sent_again(server)] == [(HS2, removal.event_id)]


def test_who_was_banned_before_their_join_was_here_hears_of_that(server: Server) -> None:
    """Their server was told that they are in."""
    space_id = server.create_community("owner")
    server.settle()
    server.community.under_way.begin(space_id, ANN)
    ban = resolve(server.api.update_room_membership(OWNER, ANN, space_id, "ban"))
    server.api.late_join(ANN, space_id)
    server.api.advance(SOON)
    assert [(name, e.event_id) for name, e in sent_again(server)] == [(HS2, ban.event_id)]


def test_a_removal_from_an_earlier_time_is_over(server: Server) -> None:
    space_id = server.create_community("owner")
    server.settle()
    comes_in(server, ANN, space_id)
    removal = resolve(server.api.update_room_membership(OWNER, ANN, space_id, "kick"))
    server.api.advance(LATER)
    assert {e.event_id for _, e in sent_again(server)} == {removal.event_id}
    comes_in(server, ANN, space_id)
    ban = resolve(server.api.update_room_membership(OWNER, ANN, space_id, "ban"))
    stored = server.api.stored_events[ban.event_id]
    stored.unsigned["replaces_state"] = removal.event_id  # made before the join was here
    server.api.advance(SOON)
    assert [(name, e.event_id) for name, e in sent_again(server)] == [(HS2, ban.event_id)]


def test_who_leaves_at_once_knows_it(server: Server) -> None:
    space_id = server.create_community("owner")
    server.settle()
    comes_in(server, ANN, space_id)
    server.api.remote(ANN, ANN, space_id, "leave")
    rename(server, space_id, "a new name")
    server.api.advance(LATER)
    assert sent_again(server) == []


def test_who_is_removed_and_invited_again_is_left_with_the_invitation(server: Server) -> None:
    space_id = server.create_community("owner")
    server.settle()
    comes_in(server, ANN, space_id)
    for action in ("kick", "invite"):
        resolve(server.api.update_room_membership(OWNER, ANN, space_id, action))
    server.api.advance(LATER)
    assert sent_again(server) == []
