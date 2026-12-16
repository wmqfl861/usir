# SPDX-License-Identifier: AGPL-3.0-only
"""The purge round, the guard against expired events coming back, and copies of other
servers' communities, on the simulated servers of ``wp2_fakes`` with compressed days."""

from __future__ import annotations

from typing import Any

import pytest
from synapse.api.errors import Codes
from synapse.module_api import NOT_SPAM
from wp2_fakes import FakeEvent, Server, start_server

from usir_synapse.common.rooms import RoomKind
from usir_synapse.common.testing import resolve
from usir_synapse.retention import FIRST_ROUND_MS, Retention

DAY = 1000  # retention.day_ms: one day of the tests is a second
HS1 = "hs1.usir.test"
HS2 = "hs2.usir.test"
ANN = f"@ann:{HS1}"
CAT = f"@cat:{HS2}"


def start(server_name: str = HS1, **tunables: Any) -> Server:
    # No message rate limit: the tests send their old messages all at once.
    defaults = {"retention.day_ms": DAY, "common.messages_per_minute": 0}
    return start_server(
        server_name, subpackages=("community", "retention"), **{**defaults, **tunables}
    )


def retention(server: Server) -> Retention:
    part: Retention = server.part("retention")
    return part


def rooms_by_kind(server: Server, room_ids: list[str]) -> dict[RoomKind, str]:
    kinds = {}
    for room_id in room_ids:
        kind = resolve(server.module.ctx.rooms.classify(room_id, remote=True)).kind
        kinds[kind] = room_id
    return kinds


def community_rooms(server: Server, space_id: str) -> list[str]:
    channels = [r for r, s in server.community.reconciler.channel_spaces.items() if s == space_id]
    return [space_id, *sorted(channels)]


def messages(server: Server, room_id: str) -> list[int]:
    """The origin_server_ts of the messages the room still has."""
    return [e.origin_server_ts for e in server.api.rooms[room_id].timeline if e.state_key is None]


def fill(server: Server, room_ids: list[str], sender: str, ages_days: list[int]) -> None:
    now = server.api.clock.now_ms
    for room_id in room_ids:
        for age in ages_days:
            server.api.message(sender, room_id, ts=now - age * DAY)


def test_a_round_purges_chat_channels_and_keeps_announcements_files_and_the_space() -> None:
    server = start()
    space = server.create_community("ann")
    rooms = rooms_by_kind(server, community_rooms(server, space))
    assert set(rooms) == {RoomKind.SPACE, RoomKind.CHAT, RoomKind.ANNOUNCEMENT, RoomKind.FILES}
    fill(server, list(rooms.values()), ANN, [200, 100, 10])
    now = server.api.clock.now_ms
    stats = resolve(retention(server).round())
    assert (stats.rooms, stats.purged, stats.kept, stats.failed) == (4, 1, 3, 0)
    assert server.admin.purges == [(rooms[RoomKind.CHAT], now - 90 * DAY)]
    # The last message before the cut stays, as in Synapse; this server's own go too.
    assert messages(server, rooms[RoomKind.CHAT]) == [now - 100 * DAY, now - 10 * DAY]
    for kind in (RoomKind.SPACE, RoomKind.ANNOUNCEMENT, RoomKind.FILES):
        assert messages(server, rooms[kind]) == [now - 200 * DAY, now - 100 * DAY, now - 10 * DAY]


def test_the_channel_keeps_what_the_community_states_within_this_servers_range() -> None:
    server = start()
    space = server.create_community("ann", retention_days=7)
    chat = rooms_by_kind(server, community_rooms(server, space))[RoomKind.CHAT]
    fill(server, [chat], ANN, [8])
    now = server.api.clock.now_ms
    resolve(retention(server).round())
    assert server.admin.purges == [(chat, now - 7 * DAY)]
    # The operator narrows the range below what the community states.
    resolve(server.module.ctx.tunables.update({"community.retention_max_days": 5}))
    retention(server).policies.forget(chat)
    now = server.api.clock.now_ms
    resolve(retention(server).round())
    assert server.admin.purges[-1] == (chat, now - 5 * DAY)


def test_rooms_that_are_not_community_rooms_keep_the_operators_default() -> None:
    server = start(**{"retention.other_days": 4})
    server.api.login("bob")
    room_id, _ = resolve(server.api.create_room(f"@bob:{HS1}", {"room_version": "12"}))
    fill(server, [room_id], f"@bob:{HS1}", [5])
    now = server.api.clock.now_ms
    stats = resolve(retention(server).round())
    assert server.admin.purges == [(room_id, now - 4 * DAY)]
    assert (stats.rooms, stats.purged) == (1, 1)


def test_nothing_to_purge_and_failed_purges_are_counted() -> None:
    server = start(**{"retention.purge_timeout_s": 10})
    space = server.create_community("ann")
    chat = rooms_by_kind(server, community_rooms(server, space))[RoomKind.CHAT]
    stats = resolve(retention(server).round())
    assert (stats.empty, stats.purged) == (1, 0)  # every event is younger than 90 days
    fill(server, [chat], ANN, [100, 95])
    server.admin.purge_status = "failed"
    assert resolve(retention(server).round()).failed == 1
    fill(server, [chat], ANN, [99, 98])
    server.admin.purge_status = "active"  # never ends: the round goes on after the timeout
    started = server.api.clock.now_ms
    stats = resolve(retention(server).round())
    assert stats.failed == 1 and stats.kept == 3
    assert server.api.clock.now_ms - started >= 10_000
    assert stats.heavy == 1 and stats.heavy_ms >= 10_000  # numbers for the round's log


def test_the_round_runs_a_while_after_the_start_and_then_every_interval() -> None:
    server = start(**{"retention.interval_s": 3600})
    part = retention(server)

    def tick() -> None:
        server.api.run_looping_call("usir_retention_round")

    tick()
    assert part.last_round is None
    server.api.clock.advance(FIRST_ROUND_MS)
    tick()
    first = part.last_round
    assert first is not None
    server.api.clock.advance(1_000_000)
    tick()
    assert part.last_round is first
    server.api.clock.advance(3_600_000 - 1_000_000)
    tick()
    assert part.last_round is not first


def test_server_info_names_this_servers_dm_retention() -> None:
    server = start(**{"retention.dm_days": 2})
    info = resolve(server.module.ctx.server_info.build())
    assert info["retention"]["dm_days"] == 2


# -- copies of another server's community -------------------------------------------


def copied_community(**tunables: Any) -> tuple[Server, Server, dict[RoomKind, str]]:
    """A community of hs1 that a user of hs2 joined: hs2 holds a copy of every room."""
    hs1 = start_server(HS1)
    space = hs1.create_community("ann")
    room_ids = community_rooms(hs1, space)
    hs2 = start(HS2, **tunables)
    hs2.api.copy_rooms(hs1.api, room_ids)
    for room_id in room_ids:
        hs2.api.join_copy(CAT, room_id)
    return hs1, hs2, rooms_by_kind(hs2, room_ids)


def test_copies_are_purged_by_their_kind_with_this_servers_range() -> None:
    _, hs2, rooms = copied_community(**{"community.retention_max_days": 30})
    assert set(rooms) == {RoomKind.SPACE, RoomKind.CHAT, RoomKind.ANNOUNCEMENT, RoomKind.FILES}
    fill(hs2, list(rooms.values()), ANN, [100, 40, 10])
    now = hs2.api.clock.now_ms
    stats = resolve(retention(hs2).round())
    assert (stats.purged, stats.kept, stats.deleted) == (1, 3, 0)
    # The community keeps 90 days; this server only 30.
    assert hs2.admin.purges == [(rooms[RoomKind.CHAT], now - 30 * DAY)]
    assert messages(hs2, rooms[RoomKind.CHAT]) == [now - 40 * DAY, now - 10 * DAY]
    assert len(messages(hs2, rooms[RoomKind.ANNOUNCEMENT])) == 3


def test_copies_go_when_no_member_of_this_server_is_left() -> None:
    _, hs2, rooms = copied_community()
    chat = rooms[RoomKind.CHAT]
    hs2.api.room(chat).state[("m.room.member", CAT)].content["membership"] = "leave"
    stats = resolve(retention(hs2).round())
    assert hs2.admin.deleted == [chat]
    assert (stats.deleted, stats.kept) == (1, 3)
    assert chat not in hs2.api.rooms


def test_copies_go_when_the_community_was_dissolved() -> None:
    hs1, hs2, rooms = copied_community()
    space = rooms[RoomKind.SPACE]
    marker = hs2.api._event(
        hs2.api.room(space), "org.usir.community.dissolved", hs1.module.ctx.service.user_id, {}, ""
    )
    hs2.api._persist(hs2.api.room(space), marker, local=False)
    stats = resolve(retention(hs2).round())
    assert stats.deleted == 4
    assert sorted(hs2.admin.deleted) == sorted(rooms.values())
    assert not hs2.api.rooms


def test_this_servers_own_communities_are_never_deleted_as_copies() -> None:
    server = start()
    space = server.create_community("ann")
    service = server.module.ctx.service.user_id
    # Even if Synapse counted none of this server's members in them.
    listing = [
        {"room_id": room_id, "creator": service, "joined_local_members": 0}
        for room_id in community_rooms(server, space)
    ]
    server.admin.respond("GET", r"/v1/rooms\?.*", 200, {"rooms": listing})
    stats = resolve(retention(server).round())
    assert (stats.rooms, stats.deleted, stats.kept) == (4, 0, 3)
    assert server.admin.deleted == []


# -- the guard ------------------------------------------------------------------------


def guard(server: Server) -> Any:
    [check] = server.api.module_callbacks["check_event_for_spam"]
    return check


def event(room_id: str, ts: int, *, state_key: str | None = None) -> FakeEvent:
    return FakeEvent("$x", room_id, "m.room.encrypted", ANN, {}, ts, 1, state_key)


@pytest.mark.parametrize("kind", [RoomKind.CHAT, RoomKind.ANNOUNCEMENT])
def test_expired_events_from_other_servers_are_refused(kind: RoomKind) -> None:
    _, hs2, rooms = copied_community(**{"community.retention_max_days": 30})
    check = guard(hs2)
    now = hs2.api.clock.now_ms
    room_id = rooms[kind]
    expected = Codes.FORBIDDEN if kind is RoomKind.CHAT else NOT_SPAM
    # Older than this server keeps the channel, younger than the community does.
    assert resolve(check(event(room_id, now - 40 * DAY))) is expected
    assert resolve(check(event(room_id, now - 20 * DAY))) is NOT_SPAM
    assert resolve(check(event(room_id, now - 400 * DAY, state_key=""))) is NOT_SPAM
    assert resolve(check(event(room_id, now))) is NOT_SPAM
    assert retention(hs2).guard.take_refused() == (1 if kind is RoomKind.CHAT else 0)
    assert retention(hs2).guard.take_refused() == 0


def test_expired_events_of_other_rooms_are_refused_too() -> None:
    server = start()
    server.api.login("bob")
    room_id, _ = resolve(server.api.create_room(f"@bob:{HS1}", {"room_version": "12"}))
    check = guard(server)
    now = server.api.clock.now_ms
    assert resolve(check(event(room_id, now - 4 * DAY))) is Codes.FORBIDDEN
    assert resolve(check(event(room_id, now - 2 * DAY))) is NOT_SPAM
