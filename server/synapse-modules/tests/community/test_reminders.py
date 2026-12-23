# SPDX-License-Identifier: AGPL-3.0-only
"""A server that does not know of the removal of its user is told once more, when that user
writes. Between two servers: tests/e2e/wp2/test_missed_removals.py."""

from __future__ import annotations

from typing import Any

import pytest
from synapse.api.errors import RequestSendFailed
from synapse.module_api import NOT_SPAM
from test_reconciler import OWNER, channels
from wp2_fakes import MEMBER, SERVICE, FakeEvent, Server, start_server

from usir_synapse.common.testing import FakePolicy, resolve
from usir_synapse.community import reminders
from usir_synapse.community.reminders import AGAIN_MS, MAX_SIGNS

HS1, HS2, HS3 = "hs1.usir.test", "hs2.usir.test", "hs3.usir.test"
RITA, SAM = f"@rita:{HS2}", f"@sam:{HS2}"
#: An admin on a third server.
TOM = f"@tom:{HS3}"


def community(server: Server, *members: str) -> tuple[str, list[str]]:
    space_id = server.create_community("owner")
    server.settle()
    rooms = sorted(channels(server, space_id).values())
    for user_id in members:
        for room_id in (space_id, *rooms):
            server.api.remote(user_id, user_id, room_id, "join")
    server.settle()
    return space_id, rooms


def act(server: Server, target: str, space_id: str, action: str = "kick") -> str:
    """The owner acts on a member, and the channels follow; returns the event."""
    server.api.advance(1000)
    event = resolve(server.api.update_room_membership(OWNER, target, space_id, action))
    server.settle()
    return str(event.event_id)


def writes(server: Server, user_id: str, room_id: str, *, after_ms: int = 1000) -> None:
    """The user's server sends what they wrote; ``after_ms`` from now by its clock."""
    server.api.advance(1000)
    event = server.api._event(server.api.room(room_id), "m.room.message", user_id, {}, None)
    event.origin_server_ts += after_ms - 1000
    arrives(server, event)


def arrives(server: Server, event: Any) -> None:
    for check in server.api.module_callbacks["check_event_for_spam"]:
        assert resolve(check(event)) == NOT_SPAM
    server.settle(horizon_ms=0)


def told(server: Server) -> list[tuple[str, list[str]]]:
    sent = server.api._hs.federation_sender.transactions
    return [(to, [event.event_id for event in events]) for to, events in sent]


def removals_from(server: Server, user_id: str, rooms: list[str]) -> list[str]:
    """What took the user out of each room."""
    events = [server.api.room(room_id).state[(MEMBER, user_id)] for room_id in rooms]
    assert all(event.membership in ("leave", "ban") for event in events)
    return [event.event_id for event in events]


def test_a_removed_user_who_still_writes_shows_that_their_server_does_not_know() -> None:
    server = start_server()
    space_id, rooms = community(server, RITA)
    removal = act(server, RITA, space_id)
    writes(server, RITA, rooms[1])
    [(to, events)] = told(server)
    assert to == HS2
    assert events[0] == removal
    assert sorted(events[1:]) == sorted(removals_from(server, RITA, rooms))


def test_it_is_said_at_most_every_ten_minutes() -> None:
    server = start_server()
    space_id, rooms = community(server, RITA, SAM)
    act(server, RITA, space_id)
    act(server, SAM, space_id)
    for room_id in (*rooms, *rooms):
        writes(server, RITA, room_id)
    assert len(told(server)) == 1
    writes(server, SAM, rooms[0])
    assert len(told(server)) == 2
    server.api.advance(AGAIN_MS)
    writes(server, RITA, rooms[0])
    assert len(told(server)) == 3
    assert told(server)[2] == told(server)[0]


def test_what_was_written_before_the_removal_shows_nothing() -> None:
    server = start_server()
    space_id, rooms = community(server, RITA)
    act(server, RITA, space_id)
    writes(server, RITA, rooms[0], after_ms=-60_000)
    assert told(server) == []


def test_who_applies_again_or_leaves_knows_that_they_are_out() -> None:
    server = start_server()
    space_id, _ = community(server, RITA)
    act(server, RITA, space_id)
    server.api.advance(1000)
    for membership in ("knock", "leave", "join"):
        content = {"membership": membership}
        arrives(server, server.api._event(server.api.room(space_id), MEMBER, RITA, content, RITA))
    assert told(server) == []


def test_a_server_that_has_somebody_in_the_room_needs_no_reminder() -> None:
    server = start_server()
    space_id, rooms = community(server, RITA, SAM)
    act(server, RITA, space_id)
    event = server.api._event(server.api.room(rooms[0]), "m.room.message", RITA, {}, None)
    for check in server.api.module_callbacks["check_event_for_spam"]:
        resolve(check(event))
    # As with everything that members write, there is nothing to look at.
    due = [call.desc for call in server.api.delayed_calls if call.active()]
    assert "usir_community_reminders" not in due
    server.settle(horizon_ms=0)
    assert told(server) == []


def test_somebody_who_was_never_there_or_left_by_themselves_or_is_invited_again() -> None:
    server = start_server()
    space_id, rooms = community(server, RITA)
    writes(server, SAM, space_id)
    act(server, RITA, space_id)
    writes(server, SAM, rooms[0])
    # Their server would lose the invitation.
    act(server, RITA, space_id, "invite")
    writes(server, RITA, space_id)
    assert told(server) == []
    server.api.remote(RITA, RITA, space_id, "join")
    server.settle()
    server.api.advance(1000)
    server.api.remote(RITA, RITA, space_id, "leave")
    writes(server, RITA, space_id)
    # Nobody else can say what a server's own users did.
    [(_, events)] = told(server)
    assert space_id not in {server.api.stored_events[event].room_id for event in events}


def test_a_ban_that_was_lifted_since_is_what_took_them_out() -> None:
    server = start_server()
    space_id, rooms = community(server, RITA)
    ban = act(server, RITA, space_id, "ban")
    bans = removals_from(server, RITA, rooms)
    act(server, RITA, space_id, "unban")
    assert set(removals_from(server, RITA, rooms)).isdisjoint(bans)
    writes(server, RITA, rooms[0])
    [(_, events)] = told(server)
    assert events[0] == ban and sorted(events[1:]) == sorted(bans)


def test_each_server_repeats_only_what_its_own_users_did() -> None:
    """An admin on a third server removes the member from the space; the service account, on
    the community's server, does it in the channels."""
    server = start_server()
    space_id, rooms = community(server, RITA, TOM)
    resolve(
        server.api.create_and_send_event_into_room(
            {
                "type": "org.usir.community.roles",
                "room_id": space_id,
                "sender": OWNER,
                "state_key": "",
                "content": {"v": 1, "admins": [TOM]},
            }
        )
    )
    server.settle()
    third = start_server(HS3)
    third.api.copy_rooms(server.api, [space_id, *rooms])
    third.api.clock.now_ms = server.api.clock.now_ms
    # Its copy of the space lists the removal as its own user's.
    removal = resolve(third.api.update_room_membership(TOM, RITA, space_id, "kick"))
    server.api.remote(TOM, RITA, space_id, "kick")
    server.settle()
    for room_id in rooms:
        third.api.remote(SERVICE, RITA, room_id, "kick")
    writes(server, RITA, rooms[0])
    writes(third, RITA, rooms[0])
    [(_, events)] = told(server)
    assert sorted(events) == sorted(removals_from(server, RITA, rooms))
    assert told(third) == [(HS2, [removal.event_id])]


def test_a_blocked_server_and_a_room_of_no_community_get_nothing() -> None:
    server = start_server()
    space_id, rooms = community(server, RITA)
    act(server, RITA, space_id)
    chat, _ = resolve(server.api.create_room(OWNER, {"room_version": "12"}))
    resolve(server.api.update_room_membership(OWNER, RITA, chat, "invite"))
    server.api.remote(RITA, RITA, chat, "join")
    server.api.advance(1000)
    resolve(server.api.update_room_membership(OWNER, RITA, chat, "kick"))
    writes(server, RITA, chat)
    assert told(server) == []
    policy = FakePolicy()
    policy.blocked_servers.add(HS2)
    server.module.ctx.policy.install(policy, owner="test")
    writes(server, RITA, rooms[0])
    assert told(server) == []


def test_a_transaction_that_fails_is_left_at_that(caplog: pytest.LogCaptureFixture) -> None:
    server = start_server()
    space_id, rooms = community(server, RITA, SAM)
    act(server, RITA, space_id)
    act(server, SAM, space_id)
    server.api._hs.federation_sender.failure = RequestSendFailed(OSError(), can_retry=True)
    writes(server, RITA, rooms[0])
    assert told(server) == []
    assert "RequestSendFailed" in caplog.text
    assert "rita" not in caplog.text and HS2 not in caplog.text
    writes(server, SAM, rooms[0])
    assert len(told(server)) == 1


def test_no_event_fails_because_of_what_is_in_it() -> None:
    """Synapse would drop it with everything that came along, and what follows it later."""
    server = start_server()
    space_id, rooms = community(server, RITA)
    act(server, RITA, space_id)
    writes(server, "@x:not_a.host", rooms[0])
    event = server.api._event(server.api.room(rooms[0]), "m.room.message", RITA, {}, None)
    event.origin_server_ts = None
    arrives(server, event)
    assert told(server) == []


def test_a_flood_of_events_is_not_all_kept(monkeypatch: pytest.MonkeyPatch) -> None:
    server = start_server()
    space_id, _ = community(server)
    looked: list[str] = []
    asked: list[str] = []
    store = server.api._hs.get_datastores().main
    is_host_joined = store.is_host_joined

    async def look(self: Any, room_id: str, user_id: str, sent_ms: int) -> None:
        looked.append(user_id)

    async def ask(room_id: str, host: str) -> bool:
        asked.append(host)
        return bool(await is_host_joined(room_id, host))

    monkeypatch.setattr(reminders.Reminders, "_look", look)
    monkeypatch.setattr(store, "is_host_joined", ask)
    room = server.api.room(space_id)
    for n in range(MAX_SIGNS + 50):
        event: FakeEvent = server.api._event(room, "m.room.message", f"@u{n}:{HS2}", {}, None)
        for check in server.api.module_callbacks["check_event_for_spam"]:
            resolve(check(event))
    server.settle(horizon_ms=0)
    assert len(looked) == len(asked) == MAX_SIGNS
