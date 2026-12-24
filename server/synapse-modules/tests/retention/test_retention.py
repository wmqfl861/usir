# SPDX-License-Identifier: AGPL-3.0-only
"""The purge round, the guard against expired events coming back, and copies of other
servers' communities, on the simulated servers of ``wp2_fakes`` with compressed days."""

from __future__ import annotations

import logging
from collections.abc import Iterable
from itertools import pairwise
from types import SimpleNamespace
from typing import Any
from urllib.parse import quote

import pytest
from synapse.api.constants import MAX_DEPTH
from synapse.api.errors import Codes, HttpResponseException, RequestSendFailed, SynapseError
from synapse.module_api import NOT_SPAM
from wp2_fakes import FakeEvent, Server, assert_read_in_part, start_server

from usir_synapse.common.error_codes import USIR_COMMUNITY_DISSOLVED
from usir_synapse.common.rooms import RoomClass, RoomKind
from usir_synapse.common.router import Group
from usir_synapse.common.service import AdminApiError
from usir_synapse.common.testing import FakeRequest, resolve
from usir_synapse.common.tunables import LOWER_WAIT_MS
from usir_synapse.retention import FIRST_ROUND_MS, FULL_ROUND_MS, Retention, existence, history
from usir_synapse.retention.hours import HOUR_MS
from usir_synapse.retention.policy import DAY_MS
from usir_synapse.retention.purger import RoundStats

DAY = 1000  # retention.day_ms: one day of the tests is a second
MINUTE = 60_000
#: For the tests about how a dissolution goes on over minutes and months.
REAL_DAYS = {"retention.day_ms": DAY_MS}
HS1 = "hs1.usir.test"
HS2 = "hs2.usir.test"
HS3 = "hs3.usir.test"
ANN = f"@ann:{HS1}"
CAT = f"@cat:{HS2}"
DISSOLVED = "org.usir.community.dissolved"
STATUS = "org.usir.community.status"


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


def with_content(server: Server, room_id: str) -> list[int]:
    """Of those messages, the ones that can still be read."""
    timeline = server.api.rooms[room_id].timeline
    return [e.origin_server_ts for e in timeline if e.state_key is None and e.content]


def cut(server: Server, room_id: str) -> tuple[str, str]:
    """The purge that leaves a room as it is now: up to the first event it still has."""
    left = [e.depth for _, e in server.api.rooms[room_id].arrivals()]
    return room_id, f"t{min(left)}-0"


def fill(server: Server, room_ids: list[str], sender: str, ages_days: list[int]) -> None:
    now = server.api.clock.now_ms
    for room_id in room_ids:
        for age in ages_days:
            ts = now - age * DAY
            server.api.message(sender, room_id, ts=ts)
            resolve(retention(server).store.add_hour(room_id, ts // HOUR_MS))


def test_a_round_purges_chat_channels_and_keeps_announcements_files_and_the_space() -> None:
    server = start()
    space = server.create_community("ann")
    rooms = rooms_by_kind(server, community_rooms(server, space))
    assert set(rooms) == {RoomKind.SPACE, RoomKind.CHAT, RoomKind.ANNOUNCEMENT, RoomKind.FILES}
    fill(server, list(rooms.values()), ANN, [200, 100, 10])
    now = server.api.clock.now_ms
    stats = resolve(retention(server).round())
    assert (stats.rooms, stats.purged, stats.kept, stats.failed) == (4, 1, 3, 0)
    assert server.admin.purges == [cut(server, rooms[RoomKind.CHAT])]
    assert messages(server, rooms[RoomKind.CHAT]) == [now - 10 * DAY]  # this server's own go too
    for kind in (RoomKind.SPACE, RoomKind.ANNOUNCEMENT, RoomKind.FILES):
        assert messages(server, rooms[kind]) == [now - 200 * DAY, now - 100 * DAY, now - 10 * DAY]


def test_the_channel_keeps_what_the_community_states_within_this_servers_range() -> None:
    server = start()
    space = server.create_community("ann", retention_days=7)
    chat = rooms_by_kind(server, community_rooms(server, space))[RoomKind.CHAT]
    fill(server, [chat], ANN, [8, 6, 4])
    now = server.api.clock.now_ms
    resolve(retention(server).round())
    assert server.admin.purges == [cut(server, chat)]
    assert messages(server, chat) == [now - 6 * DAY, now - 4 * DAY]


def test_a_shorter_range_deletes_nothing_for_a_week() -> None:
    """Below what the community states. By then the operator who did not mean it, or whose
    session somebody else has, may have taken it back."""
    server = start(**REAL_DAYS)
    space = server.create_community("ann", retention_days=90)
    chat = rooms_by_kind(server, community_rooms(server, space))[RoomKind.CHAT]
    sent = server.api.clock.now_ms
    for age in (30, 1):
        ts = sent - age * DAY_MS
        server.api.message(ANN, chat, ts=ts)
        resolve(retention(server).store.add_hour(chat, ts // HOUR_MS))
    tunables = server.module.ctx.tunables
    resolve(tunables.update({"community.retention_max_days": 10}))
    for wait_ms in (0, LOWER_WAIT_MS - 1):
        server.api.clock.advance(wait_ms)
        resolve(retention(server).round())
        assert server.admin.purges == []
    server.api.clock.advance(1)
    resolve(retention(server).round())
    assert server.admin.purges == [cut(server, chat)]
    assert messages(server, chat) == [sent - DAY_MS]


def test_rooms_that_are_not_community_rooms_keep_the_operators_default() -> None:
    server = start(**{"retention.other_days": 4})
    server.api.login("bob")
    room_id, _ = resolve(server.api.create_room(f"@bob:{HS1}", {"room_version": "12"}))
    fill(server, [room_id], f"@bob:{HS1}", [5, 3])
    now = server.api.clock.now_ms
    stats = resolve(retention(server).round())
    assert server.admin.purges == [cut(server, room_id)]
    assert messages(server, room_id) == [now - 3 * DAY]
    assert (stats.rooms, stats.purged) == (1, 1)


def test_dm_rooms_keep_their_own_days_once_they_are_classified_as_such() -> None:
    server = start(**{"retention.other_days": 5, "retention.dm_days": 2})
    bob = f"@bob:{HS1}"
    server.api.login("bob")
    dm, _ = resolve(server.api.create_room(bob, {"room_version": "12"}))
    other, _ = resolve(server.api.create_room(bob, {"room_version": "12"}))

    async def dm_rooms(room_id: str) -> RoomClass | None:  # stands in for WP1's dm package
        return RoomClass(RoomKind.DM) if room_id == dm else None

    server.module.ctx.rooms.register("wp1", dm_rooms)
    fill(server, [dm, other], bob, [6, 3, 1])
    now = server.api.clock.now_ms
    resolve(retention(server).round())
    assert sorted(server.admin.purges) == sorted([cut(server, dm), cut(server, other)])
    assert messages(server, dm) == [now - DAY]
    assert messages(server, other) == [now - 3 * DAY, now - DAY]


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


def purger_logs(caplog: pytest.LogCaptureFixture) -> list[logging.LogRecord]:
    records = [r for r in caplog.records if r.name == "usir_synapse.retention.purger"]
    caplog.clear()
    return records


def test_failures_are_logged_once_a_round_for_each_kind_and_without_the_room(
    caplog: pytest.LogCaptureFixture,
) -> None:
    server = start()
    chats = []
    for owner in ("ann", "bob"):
        space = server.create_community(owner)
        chats.append(rooms_by_kind(server, community_rooms(server, space))[RoomKind.CHAT])
    caplog.set_level(logging.INFO)

    fill(server, chats, ANN, [100])
    server.admin.purge_status = "failed"
    assert resolve(retention(server).round()).failed == 2
    [record] = purger_logs(caplog)
    assert record.levelno == logging.WARNING and not record.exc_info
    assert "a purge ended as failed" in record.getMessage()

    fill(server, chats, ANN, [99])
    server.admin.respond("GET", r"/v1/purge_history_status/.*", 500, {"errcode": "M_UNKNOWN"})
    assert resolve(retention(server).round()).failed == 2
    [record] = purger_logs(caplog)
    assert record.levelno == logging.WARNING and not record.exc_info
    assert "the admin API answered 500 M_UNKNOWN" in record.getMessage()

    # Synapse stopping while a round runs (a restart): the requests in flight fail.
    send = server.admin.send
    raised: list[Exception] = []

    async def failing(method: str, url: str, headers: dict[str, str], body: Any) -> Any:
        if "/purge_history_status/" in url and raised:
            raise raised[0]
        return await send(method, url, headers, body)

    server.admin.send = failing  # type: ignore[method-assign]
    raised.append(ConnectionError("Connection to the other side was lost"))
    assert resolve(retention(server).round()).failed == 2
    [record] = purger_logs(caplog)
    assert record.levelno == logging.WARNING and not record.exc_info
    assert "(the admin API could not be reached: ConnectionError)" in record.getMessage()

    # Anything else is a fault of the module: logged with its traceback.
    raised[0] = KeyError("none of the above")
    assert resolve(retention(server).round()).failed == 2
    [record] = purger_logs(caplog)
    assert record.levelno == logging.ERROR and record.exc_info
    assert "(KeyError)" in record.getMessage()

    server.admin.send = send  # type: ignore[method-assign]
    server.admin.responses.clear()
    server.admin.purge_status = "complete"
    assert resolve(retention(server).round()).purged == 2  # the next round tries again
    for record in caplog.records:
        assert "!" not in record.getMessage() and "@" not in record.getMessage()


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


#: Whom Synapse can name as the creator of the rooms of another server's community: nobody
#: once it first heard of them through an invitation, and whoever a third server says once
#: a user here tried to join them through that one.
NOTED = pytest.mark.parametrize(
    "noted",
    [None, "", f"@mallory:{HS3}", f"@usir-service:{HS2}"],
    ids=["the creator", "nobody", "another server's user", "this server's service account"],
)


def copied_community(
    *, noted: str | None = None, **tunables: Any
) -> tuple[Server, Server, dict[RoomKind, str]]:
    """A community of hs1 that a user of hs2 joined: hs2 holds a copy of every room.
    ``noted``: whom Synapse there names as the creator of the rooms, if not who it is."""
    hs1 = start_server(HS1)
    space = hs1.create_community("ann")
    room_ids = community_rooms(hs1, space)
    hs2 = start(HS2, **tunables)
    hs2.api.copy_rooms(hs1.api, room_ids)
    if noted is not None:
        hs2.api.noted_creators.update(dict.fromkeys(room_ids, noted))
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
    assert hs2.admin.purges == [cut(hs2, rooms[RoomKind.CHAT])]
    assert messages(hs2, rooms[RoomKind.CHAT]) == [now - 10 * DAY]
    assert len(messages(hs2, rooms[RoomKind.ANNOUNCEMENT])) == 3


def arrive(server: Server, room_id: str, sender: str, event_type: str, content: Any) -> None:
    """A state event from another server, as federation brings it."""
    room = server.api.room(room_id)
    server.api._persist(room, server.api._event(room, event_type, sender, content, ""), local=False)


def removed_by_the_community(hs1: Server, hs2: Server, room_ids: Iterable[str]) -> None:
    """The community's server removes this server's user from the rooms; Synapse then
    drops their state here."""
    service = hs1.module.ctx.service.user_id
    for room_id in room_ids:
        hs2.api.remote(service, CAT, room_id, "kick")
        assert resolve(hs2.api.get_room_state(room_id)) == {}


def test_copies_that_this_servers_users_left_stay_and_lose_their_messages_by_time() -> None:
    hs1, hs2, rooms = copied_community()
    space = rooms[RoomKind.SPACE]
    left = [rooms[RoomKind.CHAT], rooms[RoomKind.ANNOUNCEMENT]]
    fill(hs2, [*left, space], ANN, [100, 10])
    removed_by_the_community(hs1, hs2, [*left, space])
    hs2 = hs2.restart()  # nothing of it is left in memory
    stats = resolve(retention(hs2).round())
    assert (stats.deleted, hs2.api.deleted_rooms) == (0, [])
    # They can no longer be classified: their messages go like those of other rooms. The
    # space has none, and a phone that is off has yet to find the removal in it.
    assert sorted(hs2.admin.purges) == sorted(cut(hs2, room_id) for room_id in left)
    assert [messages(hs2, room_id) for room_id in left] == [[], []]
    copies = resolve(retention(hs2).store.copies())
    assert {room_id: copies[room_id] for room_id in left} == dict.fromkeys(left, space)
    # A copy that is gone (deleted some other way) is no longer written down.
    hs2.api.rooms.pop(left[0])
    resolve(retention(hs2).round())
    assert left[0] not in resolve(retention(hs2).store.copies())


def test_a_burst_of_removals_writes_a_copy_down_once(monkeypatch: pytest.MonkeyPatch) -> None:
    hs1, hs2, rooms = copied_community()
    chat, space = rooms[RoomKind.CHAT], rooms[RoomKind.SPACE]
    others = [f"@dog{n}:{HS2}" for n in range(4)]
    for user in others:
        hs2.api.join_copy(user, chat)
    run, writes = hs2.api.run_db_interaction, []

    async def counted(desc: str, func: Any, *args: Any, **kwargs: Any) -> Any:
        if desc == "usir_retention_add_copy":
            writes.append(desc)
            if len(writes) == 1:
                raise RuntimeError("the database went away")
        return await run(desc, func, *args, **kwargs)

    monkeypatch.setattr(hs2.api, "run_db_interaction", counted)
    service, store = hs1.module.ctx.service.user_id, retention(hs2).store
    for user in others:
        hs2.api.remote(service, user, chat, "kick")
    assert len(writes) == 2  # the first one failed
    assert resolve(store.copies()) == {chat: space}
    resolve(store.forget_copies([chat]))
    hs2.api.remote(service, CAT, chat, "kick")
    assert resolve(store.copies()) == {chat: space}


def later(server: Server, ms: int) -> list[str]:
    """The round that runs so many milliseconds from now; returns the rooms it deleted."""
    server.api.clock.advance(ms)
    before = len(server.api.deleted_rooms)
    stats = resolve(retention(server).round())
    deleted = server.api.deleted_rooms[before:]
    assert (stats.deleted, stats.failed) == (len(deleted), 0)
    return deleted


@NOTED
def test_after_a_dissolution_the_copies_go_even_once_their_state_is_gone(noted: str | None) -> None:
    hs1, hs2, rooms = copied_community(noted=noted, **REAL_DAYS)
    space = rooms.pop(RoomKind.SPACE)
    # As the community's server dissolves it: the owner's marker, then everyone is taken
    # out of the space. This server's user had been out of one of the channels before.
    arrive(hs2, space, ANN, DISSOLVED, {"v": 1, "dissolved_ts": hs2.api.clock.now_ms})
    removed_by_the_community(hs1, hs2, [rooms[RoomKind.FILES], space])
    hs2 = hs2.restart()
    told: list[str] = []

    async def dissolved(space_id: str) -> None:
        told.append(space_id)

    hs2.module.ctx.hooks.community_dissolved.register("test", dissolved)
    assert later(hs2, 9 * MINUTE) == []  # a sync that meets the deletion of a room fails
    assert told == [space]  # for the files: at once
    assert sorted(later(hs2, MINUTE)) == sorted(rooms.values())
    # The space tells the phones that are off.
    assert later(hs2, 7 * DAY_MS - 11 * MINUTE) == []
    assert (hs2.admin.shut_down, hs2.admin.purges) == ([], [])
    assert later(hs2, MINUTE) == [space]
    store = retention(hs2).store
    assert (resolve(store.copies()), resolve(store.dissolved())) == ({}, {})
    assert set(told) == {space}


def test_the_channels_of_a_dissolved_community_do_not_wait_for_the_hourly_round() -> None:
    hs1, hs2, rooms = copied_community(**REAL_DAYS)
    space = rooms.pop(RoomKind.SPACE)
    part = retention(hs2)

    def tick(ms: int) -> int | None:
        """How many rooms the round deleted, if one runs so many milliseconds from now."""
        hs2.api.clock.advance(ms)
        before = part.last_round
        hs2.api.run_looping_call("usir_retention_round")
        return None if part.last_round is before or not part.last_round else part.last_round.deleted

    def dissolved() -> None:
        now = hs2.api.clock.now_ms
        arrive(hs2, space, ANN, DISSOLVED, {"v": 1, "dissolved_ts": now})
        removed_by_the_community(hs1, hs2, [space])

    assert tick(FIRST_ROUND_MS) == 0
    assert tick(20 * MINUTE) is None
    dissolved()
    assert tick(10 * MINUTE - 1) is None
    assert tick(1) == len(rooms)
    # One is enough, and the hour begins with it.
    assert tick(MINUTE) is None
    assert tick(49 * MINUTE) is None
    assert tick(10 * MINUTE) == 0
    assert hs2.api.deleted_rooms and space not in hs2.api.deleted_rooms


def test_nor_do_they_after_a_restart() -> None:
    _, hs2, rooms = copied_community(**REAL_DAYS)
    space = rooms.pop(RoomKind.SPACE)
    arrive(hs2, space, ANN, DISSOLVED, {"v": 1, "dissolved_ts": hs2.api.clock.now_ms})
    hs2 = hs2.restart()
    ran = []
    for _ in range(20):
        hs2.api.clock.advance(MINUTE)
        before = retention(hs2).last_round
        hs2.api.run_looping_call("usir_retention_round")
        if (stats := retention(hs2).last_round) is not None and stats is not before:
            ran.append(stats.deleted)
    assert ran == [0, len(rooms)]


def test_rounds_for_dissolved_communities_keep_ten_minutes_apart() -> None:
    """Another server can dissolve one community after another."""
    hs2 = start(HS2, **REAL_DAYS)
    part = retention(hs2)
    rounds: list[int] = []

    async def counted() -> None:
        rounds.append(hs2.api.clock.now_ms)
        part._last_round_ms = hs2.api.clock.now_ms
        await part.store.dissolved()

    part.round = counted  # type: ignore[assignment, method-assign]
    for minute in range(100):
        resolve(part.store.add_dissolved(f"!space{minute}", hs2.api.clock.now_ms))
        hs2.api.clock.advance(MINUTE)
        hs2.api.run_looping_call("usir_retention_round")
    apart = {after - before for before, after in pairwise(rounds)}
    assert len(rounds) == 10 and apart == {10 * MINUTE}


def test_the_space_of_a_community_dissolved_here_is_not_purged() -> None:
    server = start()
    space = server.create_community("ann")
    rooms = community_rooms(server, space)
    dissolve(server, space)
    server = server.restart()  # the reconciler no longer knows the rooms
    fill(server, rooms, ANN, [100, 10])
    assert later(server, 0) == []
    expected = [cut(server, room_id) for room_id in rooms if room_id != space]
    assert sorted(server.admin.purges) == sorted(expected)


def test_a_marker_from_someone_who_may_not_write_it_dissolves_nothing() -> None:
    hs1, hs2, rooms = copied_community()
    space = rooms[RoomKind.SPACE]
    member = f"@bob:{HS1}"
    hs2.api.remote(member, member, space, "join")
    now = hs2.api.clock.now_ms
    arrive(hs2, space, member, DISSOLVED, {"v": 1, "dissolved_ts": now})  # no owner
    arrive(hs2, space, f"@eve:{HS1}", DISSOLVED, {"v": 1, "dissolved_ts": now})  # not in it
    removed_by_the_community(hs1, hs2, rooms.values())
    assert later(hs2, 0) == []
    assert later(hs2, 100 * DAY) == []
    assert resolve(retention(hs2).store.dissolved()) == {}


def test_users_still_in_the_space_of_a_dissolved_community_are_taken_out_of_it() -> None:
    hs1, hs2, rooms = copied_community(**REAL_DAYS)
    space = rooms.pop(RoomKind.SPACE)
    arrive(hs2, space, hs1.module.ctx.service.user_id, DISSOLVED, {})  # and nothing after it
    # The channels go with their members.
    assert sorted(later(hs2, 10 * MINUTE)) == sorted(rooms.values())
    assert later(hs2, 49 * MINUTE) == []
    assert hs2.admin.shut_down == []  # the community's server may still be at it
    assert later(hs2, MINUTE) == []
    assert (hs2.admin.shut_down, hs2.api.joined_local(space)) == ([space], 0)
    assert later(hs2, 7 * DAY_MS - 61 * MINUTE) == []
    assert later(hs2, MINUTE) == [space]
    assert hs2.admin.shut_down == [space]
    assert not hs2.api.rooms


def test_a_copy_that_could_not_be_deleted_is_tried_again() -> None:
    hs1, hs2, rooms = copied_community(**REAL_DAYS)
    space = rooms.pop(RoomKind.SPACE)
    arrive(hs2, space, ANN, DISSOLVED, {"v": 1, "dissolved_ts": hs2.api.clock.now_ms})
    removed_by_the_community(hs1, hs2, [space])
    hs2.api._hs.pagination.failures.append(RuntimeError("database gone"))
    hs2.api.clock.advance(10 * MINUTE)
    stats = resolve(retention(hs2).round())
    assert (stats.deleted, stats.failed) == (2, 1)
    assert len(later(hs2, 0)) == 1
    assert set(hs2.api.rooms) == {space}


def listed(hs2: Server, rooms: dict[RoomKind, str], *left_out: str) -> None:
    """The community's server tells hs2 which channels the community has."""
    space = rooms[RoomKind.SPACE]
    creator, content = hs2.api.room(space).creator, hs2.api.room(space).content(STATUS)
    channels = {key: room for key, room in content["channels"].items() if room not in left_out}
    arrive(hs2, space, creator, STATUS, {**content, "channels": channels})


def test_a_copy_of_a_removed_channel_goes_with_everyone_in_it() -> None:
    _, hs2, rooms = copied_community(**REAL_DAYS)
    chat = rooms[RoomKind.CHAT]
    assert later(hs2, 0) == []
    listed(hs2, rooms, chat)
    # It may be a new one that the list does not name yet.
    assert later(hs2, 0) == []
    assert later(hs2, 9 * MINUTE) == []
    assert later(hs2, MINUTE) == [chat]
    assert set(hs2.api.rooms) == {*rooms.values()} - {chat}
    assert hs2.admin.shut_down == []  # nobody is taken out of it first
    assert chat not in resolve(retention(hs2).store.copies())
    assert later(hs2, 60 * MINUTE) == []


def test_a_channel_that_is_listed_again_in_time_stays() -> None:
    _, hs2, rooms = copied_community(**REAL_DAYS)
    chat = rooms[RoomKind.CHAT]
    full = hs2.api.room(rooms[RoomKind.SPACE]).content(STATUS)
    listed(hs2, rooms, chat)
    assert later(hs2, 0) == []
    creator = hs2.api.room(chat).creator
    arrive(hs2, rooms[RoomKind.SPACE], creator, STATUS, full)
    assert later(hs2, 60 * MINUTE) == []
    listed(hs2, rooms, chat)
    assert later(hs2, 0) == []  # counted from now
    assert later(hs2, 10 * MINUTE) == [chat]


@pytest.mark.parametrize("doubt", ["the space is gone", "no list", "another creator", "not a list"])
def test_a_copy_stays_where_nothing_reliable_says_that_the_channel_is_gone(doubt: str) -> None:
    hs1, hs2, rooms = copied_community(**REAL_DAYS)
    space, chat = rooms[RoomKind.SPACE], rooms[RoomKind.CHAT]
    creator = hs2.api.room(space).creator
    if doubt == "the space is gone":  # nobody here is in it any more: Synapse forgets its state
        listed(hs2, rooms, chat)
        removed_by_the_community(hs1, hs2, [space])
    elif doubt == "no list":
        arrive(hs2, space, creator, STATUS, {"v": 1, "channels": {}})
    elif doubt == "not a list":
        arrive(hs2, space, creator, STATUS, {"v": 1, "channels": [chat]})
    else:  # any server can create a room that says it is a channel of the community
        hs2.api.rooms[chat].state[("m.room.create", "")].sender = f"@mallory:{HS3}"
        hs2.api.stored_events["$" + chat[1:]].sender = f"@mallory:{HS3}"
        hs2.api.rooms[chat].state[("org.usir.channel", "")].sender = f"@mallory:{HS3}"
        listed(hs2, rooms, chat)
    for _ in range(3):
        assert later(hs2, 60 * MINUTE) == []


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
    assert server.api.deleted_rooms == []


# -- dissolutions that did not reach this server ----------------------------------------


def ask_hs1(hs1: Server, hs2: Server) -> list[tuple[str, str]]:
    """hs2's questions are answered by hs1's router; returns what hs2 asked."""
    asked: list[tuple[str, str]] = []

    async def join_info_error(server_name: str, space_id: str) -> str | None:
        asked.append((server_name, space_id))
        path = existence.JOIN_INFO_PATH + quote(space_id, safe="")
        request = FakeRequest("GET", path, client_address="198.51.100.2")
        try:
            await hs1.module.ctx.router.dispatch(Group.PUBLIC, request)
        except SynapseError as e:
            return e.errcode
        return None

    retention(hs2).existence.join_info_error = join_info_error
    return asked


def dissolve(hs1: Server, space_id: str) -> None:
    """The owner dissolves the community, and hs2 hears nothing of it."""
    content = {"v": 1, "dissolved_ts": hs1.api.clock.now_ms}
    event = {"type": DISSOLVED, "room_id": space_id, "sender": ANN, "state_key": ""}
    resolve(hs1.api.create_and_send_event_into_room({**event, "content": content}))
    hs1.settle()
    row = resolve(hs1.community.store.space(space_id))
    assert row is not None and row.state == "dissolved"


def ask(server: Server) -> int:
    return resolve(retention(server).existence.run())


@NOTED
def test_a_dissolution_while_this_server_was_offline_is_found_by_asking(noted: str | None) -> None:
    hs1, hs2, rooms = copied_community(noted=noted)
    space = rooms[RoomKind.SPACE]
    asked = ask_hs1(hs1, hs2)
    assert (ask(hs2), asked) == (0, [])  # no round looked at the rooms yet
    resolve(retention(hs2).round())
    assert (ask(hs2), asked) == (0, [(HS1, space)])
    dissolve(hs1, space)
    hs2.api.clock.advance(DAY - 1)
    assert (ask(hs2), len(asked)) == (0, 1)
    hs2.api.clock.advance(1)
    assert later(hs2, 0) == []
    assert (ask(hs2), len(asked)) == (1, 2)
    assert sorted([*later(hs2, DAY), space]) == sorted(rooms.values())
    assert hs2.admin.shut_down == [space]  # its user was still in it
    hs2.api.clock.advance(DAY)
    assert (ask(hs2), len(asked)) == (0, 2)  # what is known is not asked again
    assert later(hs2, 7 * DAY) == [space]
    store = retention(hs2).store
    assert (resolve(store.copies()), resolve(store.dissolved())) == ({}, {})


@NOTED
def test_a_community_that_everyone_here_had_left_is_asked_about_after_a_start(
    noted: str | None,
) -> None:
    hs1, hs2, rooms = copied_community(noted=noted)
    removed_by_the_community(hs1, hs2, rooms.values())  # their state is gone here
    dissolve(hs1, rooms[RoomKind.SPACE])
    hs2 = hs2.restart()
    asked = ask_hs1(hs1, hs2)
    hs2.api.clock.advance(FIRST_ROUND_MS)
    hs2.api.run_looping_call("usir_retention_round")
    assert hs2.api.deleted_rooms == []
    hs2.api.run_looping_call("usir_retention_existence")
    assert asked == [(HS1, rooms[RoomKind.SPACE])]
    assert len(later(hs2, DAY)) == 3
    assert set(hs2.api.rooms) == {rooms[RoomKind.SPACE]}


@pytest.mark.parametrize(
    "answer", [None, "USIR_COMMUNITY_NOT_FOUND", "M_UNRECOGNIZED", TimeoutError()], ids=str
)
def test_no_other_answer_deletes_a_copy(answer: str | Exception | None) -> None:
    _, hs2, rooms = copied_community()

    async def join_info_error(server_name: str, space_id: str) -> str | None:
        if isinstance(answer, Exception):
            raise answer
        return answer

    retention(hs2).existence.join_info_error = join_info_error
    for _ in range(3):
        resolve(retention(hs2).round())
        assert ask(hs2) == 0
        hs2.api.clock.advance(DAY)
    assert hs2.api.deleted_rooms == []
    assert set(rooms.values()) <= set(hs2.api.rooms)


def test_this_servers_own_communities_are_not_asked_about() -> None:
    server = start()
    space = server.create_community("ann")
    # Not even if Synapse did not know who made their rooms.
    server.api.noted_creators.update(dict.fromkeys(community_rooms(server, space), ""))
    stats = resolve(retention(server).round())
    assert (stats.rooms, stats.failed) == (4, 0)
    assert retention(server).purger.communities == {}


def test_only_the_server_of_the_space_says_whether_the_community_was_dissolved() -> None:
    _, hs2, rooms = copied_community()
    space = rooms[RoomKind.SPACE]
    # A user here is also in rooms of a third server that claim to be channels of it.
    hs3 = start_server(HS3)
    _, *claimed = community_rooms(hs3, hs3.create_community("eve"))
    hs2.api.copy_rooms(hs3.api, claimed)
    for room_id in claimed:
        marker = hs2.api.room(room_id).state[("org.usir.channel", "")]
        marker.content = {**marker.content, "space_id": space}
        hs2.api.join_copy(CAT, room_id)
    asked: list[tuple[str, str]] = []

    async def join_info_error(server_name: str, space_id: str) -> str | None:
        asked.append((server_name, space_id))
        return USIR_COMMUNITY_DISSOLVED if server_name == HS3 else None

    retention(hs2).existence.join_info_error = join_info_error
    resolve(retention(hs2).round())
    copies = resolve(retention(hs2).store.copies())
    assert {copies[room_id] for room_id in claimed} == {space}
    assert (ask(hs2), asked) == (0, [(HS1, space)])


def test_questions_come_a_few_at_a_time_and_a_silent_server_gets_one() -> None:
    server = start()
    clock = server.api.clock
    communities = {f"!a{n}": "up.test" for n in range(existence.BATCH - 5)}
    communities |= {f"!b{n}": "down.test" for n in range(3)}
    communities |= {f"!c{n}": "blocked.test" for n in range(2)}
    communities |= {f"!d{n}": "up.test" for n in range(4)}
    asked: list[str] = []

    async def join_info_error(server_name: str, space_id: str) -> str | None:
        asked.append(space_id)
        if server_name == "down.test":
            raise RequestSendFailed(ConnectionError(), can_retry=True)
        return None

    part = existence.Existence(
        join_info_error,
        retention(server).store,
        communities=lambda: communities,
        server_allowed=lambda name: name != "blocked.test",
        every_ms=lambda: DAY,
        clock_ms=lambda: clock.now_ms,
    )
    first, later = list(communities)[: existence.BATCH], list(communities)[existence.BATCH :]
    resolve(part.run())
    assert asked == [s for s in first if s not in ("!b1", "!b2", "!c0", "!c1")]
    asked.clear()
    clock.advance(DAY)  # the first ones are due again, but the others wait longer
    resolve(part.run())
    assert asked == later + first[: existence.BATCH - len(later)]
    asked.clear()
    clock.advance(DAY - 1)  # of the first ones, what the last run left out
    resolve(part.run())
    assert asked == ["!b1"]
    asked.clear()
    clock.advance(1)
    del communities["!a0"]  # its copies are gone
    resolve(part.run())
    assert asked[0] == "!a1"


@pytest.mark.parametrize(
    ("outcome", "expected"),
    [
        ({"v": 1}, None),
        (
            HttpResponseException(410, "Gone", b'{"errcode": "USIR_COMMUNITY_DISSOLVED"}'),
            "USIR_COMMUNITY_DISSOLVED",
        ),
        (HttpResponseException(410, "Gone", b"<html>"), "M_UNKNOWN"),
        (RequestSendFailed(ConnectionError(), can_retry=True), RequestSendFailed),
    ],
)
def test_the_question_goes_through_the_federation_client(outcome: Any, expected: Any) -> None:
    calls: list[Any] = []

    async def get_json(server_name: str, path: str, **options: Any) -> Any:
        calls.append((server_name, path, options))
        if isinstance(outcome, Exception):
            raise outcome
        return outcome

    client = SimpleNamespace(get_json=get_json)
    hs = SimpleNamespace(get_federation_http_client=lambda: client)
    fetch = existence.federation_join_info(SimpleNamespace(_hs=hs))
    if isinstance(expected, type):
        with pytest.raises(expected):
            resolve(fetch(HS1, "!a/b+c"))
    else:
        assert resolve(fetch(HS1, "!a/b+c")) == expected
    [(server_name, path, options)] = calls
    assert (server_name, path) == (HS1, "/_usir/public/v1/join_info/%21a%2Fb%2Bc")
    assert_read_in_part(options.pop("parser"))
    assert options == {"timeout": existence.FETCH_TIMEOUT_MS, "ignore_backoff": True}


# -- the guard ------------------------------------------------------------------------


def guard(server: Server) -> Any:
    """What Synapse asks about an event from another server: one check after another, until
    one of them refuses it."""

    async def check(event: FakeEvent) -> Any:
        for one in server.api.module_callbacks["check_event_for_spam"]:
            answer = await one(event)
            if answer is not NOT_SPAM:
                return answer
        return NOT_SPAM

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


# -- rooms where nothing came due --------------------------------------------------------

BOB = f"@bob:{HS1}"


def with_rooms(count: int) -> tuple[Server, list[str]]:
    """A server with days of the usual length and rooms that keep messages for 3 of them."""
    server = start(**REAL_DAYS, **{"retention.other_days": 3})
    server.api.login("bob")
    create = {"room_version": "12"}
    return server, [resolve(server.api.create_room(BOB, create))[0] for _ in range(count)]


def say(server: Server, room_id: str) -> int:
    """A message sent now; Synapse shows it to the module first."""
    now = server.api.clock.now_ms
    assert resolve(guard(server)(event(room_id, now))) is NOT_SPAM
    server.api.message(BOB, room_id)
    return now


def hourly(server: Server, room_id: str, count: int) -> list[int]:
    """Messages, each an hour after what happened before."""
    sent = []
    for _ in range(count):
        server.api.clock.advance(HOUR_MS)
        sent.append(say(server, room_id))
    return sent


def test_a_round_asks_only_about_the_rooms_where_something_came_due() -> None:
    server, [busy, quiet] = with_rooms(2)
    part = retention(server)

    def round_() -> tuple[int, int]:
        """Rooms asked about, and left alone."""
        stats = resolve(part.purger.round(full=False))
        assert (stats.rooms, stats.failed) == (2, 0)
        return stats.purged + stats.empty, stats.quiet

    first = say(server, busy)
    say(server, busy)
    assert round_() == (0, 2)
    server.api.clock.advance(3 * DAY_MS - 1)
    late = say(server, busy)
    assert messages(server, busy)[0] == first
    server.api.clock.advance(1 + HOUR_MS)
    assert round_() == (1, 1)
    assert server.admin.purges == [cut(server, busy)]
    assert messages(server, busy) == [late]
    # Synapse stores an event a little after the module saw it: that hour stays for a while.
    server.api.clock.advance(2 * HOUR_MS)
    assert round_() == (1, 1)
    server.api.clock.advance(HOUR_MS)
    assert round_() == (0, 2)
    assert resolve(part.store.oldest_hours()) == {busy: late // HOUR_MS}
    assert quiet not in [room_id for room_id, _ in server.admin.purges]


def test_the_first_round_and_one_a_day_ask_about_every_room() -> None:
    server, _ = with_rooms(2)
    part = retention(server)
    assert resolve(part.round()).empty == 2
    server.api.clock.advance(HOUR_MS)
    assert resolve(part.round()).quiet == 2
    server.api.clock.advance(FULL_ROUND_MS - HOUR_MS)
    assert resolve(part.round()).empty == 2
    server.api.clock.advance(HOUR_MS)
    assert resolve(part.round()).quiet == 2


def test_failed_rooms_and_rooms_that_got_an_expired_event_are_asked_about_again() -> None:
    server, [failing, returned, _] = with_rooms(3)
    part = retention(server)
    say(server, failing)
    server.api.clock.advance(3 * DAY_MS + HOUR_MS)
    server.admin.purge_status = "failed"
    stats = resolve(part.purger.round(full=False))
    assert (stats.failed, stats.quiet) == (1, 2)
    resolve(part.store.forget_hours([failing], server.api.clock.now_ms))  # only the failure left
    old = server.api.clock.now_ms - 4 * DAY_MS
    assert resolve(guard(server)(event(returned, old))) is Codes.FORBIDDEN
    # A round that breaks off before it gets to the rooms forgets neither.
    server.admin.respond("GET", r"/v1/rooms.*", 500, {"errcode": "M_UNKNOWN"})
    with pytest.raises(AdminApiError):
        resolve(part.purger.round(full=False))
    server.admin.responses.clear()
    server.admin.purge_status = "complete"
    server.admin.purges.clear()
    stats = resolve(part.purger.round(full=False))
    assert {room_id for room_id, _ in server.admin.purges} == {failing, returned}
    assert (stats.failed, stats.quiet) == (0, 1)
    assert resolve(part.purger.round(full=False)).quiet == 3


# -- where a purge ends ------------------------------------------------------------------

CAROL = f"@carol:{HS2}"
#: Also with the events read in many small pages.
PAGES = pytest.mark.parametrize("page", [history.PAGE, 2])


def due_until(server: Server, sent: int) -> RoundStats:
    """The round that runs when the message sent then has just come due (after 3 days)."""
    server.api.clock.advance(sent + 1 + 3 * DAY_MS - server.api.clock.now_ms)
    stats = resolve(retention(server).purger.round(full=False))
    assert stats.failed == 0
    return stats


def test_the_last_event_of_a_room_stays_until_another_follows() -> None:
    server, [room_id] = with_rooms(1)
    _, last = hourly(server, room_id, 2)
    assert due_until(server, last).purged == 1
    assert with_content(server, room_id) == [last]
    [new] = hourly(server, room_id, 1)
    assert due_until(server, new - 1).purged == 1
    assert with_content(server, room_id) == [new]


@pytest.mark.parametrize("later", [0, 3, 8])
def test_a_message_that_came_too_late_does_not_say_where_to_cut(later: int) -> None:
    """This server was offline for longer than the room keeps messages. Then it gets the last
    one it missed, which has expired and is refused, and ``later`` messages follow."""
    server, [room_id] = with_rooms(1)
    _, last = hourly(server, room_id, 2)
    missed = last + HOUR_MS
    server.api.clock.advance(4 * DAY_MS)
    assert resolve(guard(server)(event(room_id, missed))) is Codes.FORBIDDEN
    depth = server.api.rooms[room_id].depth() + 5
    server.api.refused_message(CAROL, room_id, ts=missed, depth=depth)
    came = server.api.clock.now_ms
    sent = hourly(server, room_id, later)
    # Until the refused one is the last that came before the cut.
    assert due_until(server, came).purged == 1
    left = [t for t in messages(server, room_id) if t != missed]
    assert left == with_content(server, room_id) == (sent or [last])


def test_a_flood_of_refused_messages_does_not_stop_a_room_from_being_purged() -> None:
    server, [room_id] = with_rooms(1)
    _, last, new = hourly(server, room_id, 3)
    for depth in range(2, 2 * history.PAGE):
        server.api.refused_message(CAROL, room_id, ts=0, depth=depth)
    stats = due_until(server, last)
    assert (stats.purged, stats.stripped) == (1, 0)
    assert with_content(server, room_id) == [new]


@PAGES
def test_messages_after_one_as_deep_as_can_be_lose_their_content(
    monkeypatch: pytest.MonkeyPatch, page: int
) -> None:
    monkeypatch.setattr(history, "PAGE", page)
    server, [room_id] = with_rooms(1)
    before = hourly(server, room_id, 3)
    server.api.clock.advance(HOUR_MS)
    deepest = server.api.message(CAROL, room_id, depth=MAX_DEPTH).origin_server_ts
    after = hourly(server, room_id, 6)
    assert {e.depth for e in server.api.rooms[room_id].timeline[-7:]} == {MAX_DEPTH}
    stats = due_until(server, after[2])
    assert (stats.purged, stats.stripped) == (1, 4)
    assert messages(server, room_id) == [deepest, *after]
    assert with_content(server, room_id) == after[3:]
    # Only what came due since then, and never the last one.
    assert due_until(server, after[3]).stripped == 1
    assert due_until(server, after[5]).stripped == 1
    assert due_until(server, after[5] + DAY_MS).stripped == 0
    assert with_content(server, room_id) == after[5:]
    [new] = hourly(server, room_id, 1)
    assert due_until(server, new - 1).stripped == 1
    assert with_content(server, room_id) == [new]
    assert messages(server, room_id) == [deepest, *after, new]
    assert before[0] not in messages(server, room_id)


@PAGES
@pytest.mark.parametrize("beside", [False, True], ids=["a lie", "a server that was cut off"])
def test_a_message_that_lies_less_deep_than_it_should_has_nothing_deleted_early(
    monkeypatch: pytest.MonkeyPatch, page: int, beside: bool
) -> None:
    """Either it follows the last one and says that it lies less deep, and so do those after
    it. Or its server did not know the others when it was written."""
    monkeypatch.setattr(history, "PAGE", page)
    server, [room_id] = with_rooms(1)
    start = server.api.rooms[room_id].depth()
    before = hourly(server, room_id, 6)
    server.api.clock.advance(HOUR_MS)
    low = server.api.message(CAROL, room_id, depth=start + 2, beside=beside).origin_server_ts
    after = hourly(server, room_id, 3)
    depths = [e.depth - start for e in server.api.rooms[room_id].timeline[-3:]]
    assert depths == ([7, 8, 9] if beside else [3, 4, 5])
    stats = due_until(server, before[4])
    assert (stats.purged, stats.stripped) == (1, 4)
    assert messages(server, room_id) == [*before[1:], low, *after]
    assert with_content(server, room_id) == [before[5], low, *after]
    # The rest of those before it go once a purge gets there.
    stats = due_until(server, after[1])
    assert with_content(server, room_id) == after[2:]
    assert (stats.purged, stats.stripped) == ((1, 0) if beside else (1, 1))
    assert messages(server, room_id) == ([] if beside else before[4:]) + after[2:]
    more = hourly(server, room_id, 6)
    assert due_until(server, more[4]).purged == 1
    assert messages(server, room_id) == more[5:]


def entered_late(server: Server, room_id: str) -> int:
    """A user of this server came into the room just now: what is there from before counts as
    never seen here. How deep the room was then."""
    room = server.api.rooms[room_id]
    for state in room.timeline:
        state.internal_metadata.outlier = True
    return room.depth()


def test_messages_fetched_later_go_by_the_time_they_were_sent() -> None:
    server, [room_id] = with_rooms(1)
    depth = entered_late(server, room_id)
    [here] = hourly(server, room_id, 1)
    fetched = [here - days * DAY_MS for days in (2, 1)]
    for n, sent in enumerate(reversed(fetched)):
        server.api.fetched_message(CAROL, room_id, ts=sent, depth=depth - n)
    part = retention(server)
    assert resolve(part.round()).purged == 0
    assert with_content(server, room_id) == [*fetched, here]
    server.api.clock.advance(FULL_ROUND_MS + HOUR_MS)
    assert resolve(part.round()).purged == 1
    assert with_content(server, room_id) == [fetched[1], here]


@PAGES
def test_messages_fetched_later_lose_their_content_where_no_purge_gets_to_them(
    monkeypatch: pytest.MonkeyPatch, page: int
) -> None:
    """Someone had claimed the greatest depth before a user of this server came."""
    monkeypatch.setattr(history, "PAGE", page)
    server, [room_id] = with_rooms(1)
    entered_late(server, room_id)
    here = server.api.message(CAROL, room_id, depth=MAX_DEPTH).origin_server_ts
    # The last ones first, page by page, and those of a page the other way round.
    ages = (1, 7, 13, 30, 40, 25, 60, 50)
    for hours in ages:
        ts = here - hours * HOUR_MS
        server.api.fetched_message(CAROL, room_id, ts=ts, depth=MAX_DEPTH)
    # And something that is no message.
    state = server.api.fetched_message(CAROL, room_id, ts=here - 60 * HOUR_MS, depth=MAX_DEPTH)
    state.type, state.state_key = "m.room.topic", ""
    part = retention(server)
    assert resolve(part.round()).stripped == 0
    assert len(with_content(server, room_id)) == 1 + len(ages)
    server.api.clock.advance(FULL_ROUND_MS)  # 48 hours old is 3 days old then
    stats = resolve(part.round())
    assert (stats.failed, stats.purged, stats.stripped) == (0, 0, 2)
    left = sorted(here - hours * HOUR_MS for hours in ages if hours < 48)
    assert sorted(with_content(server, room_id)) == [*left, here]
    server.api.clock.advance(2 * FULL_ROUND_MS + HOUR_MS)
    assert resolve(part.round()).stripped == 6
    assert with_content(server, room_id) == [here]  # the last one stays
    assert state.content


def test_a_message_from_the_future_goes_by_the_time_it_was_fetched() -> None:
    """Its server says when it was sent. It neither stays for good nor keeps the purge from
    what lies deeper."""
    server, [room_id] = with_rooms(1)
    depth = entered_late(server, room_id)
    first, last = hourly(server, room_id, 2)
    years_ahead = first + 1000 * DAY_MS
    server.api.fetched_message(CAROL, room_id, ts=years_ahead, depth=depth)
    fetched = server.api.clock.now_ms
    part = retention(server)
    server.api.clock.advance(3 * DAY_MS)
    stats = resolve(part.round())
    assert (stats.purged, stats.stripped) == (0, 1)
    assert messages(server, room_id) == [years_ahead, first, last]
    assert with_content(server, room_id) == [years_ahead, last]
    server.api.clock.advance(FULL_ROUND_MS)
    assert server.api.clock.now_ms - 3 * DAY_MS > fetched
    assert resolve(part.round()).purged == 1
    assert with_content(server, room_id) == messages(server, room_id) == [last]


def test_only_the_first_event_of_an_hour_goes_to_the_database(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    server, [one, other] = with_rooms(2)
    store = retention(server).store
    add_hour, written = store.add_hour, []

    async def counted(room_id: str, hour: int) -> None:
        written.append((room_id, hour))
        await add_hour(room_id, hour)

    monkeypatch.setattr(store, "add_hour", counted)
    hour = server.api.clock.now_ms // HOUR_MS
    for room_id in (one, one, other, one):
        say(server, room_id)
    assert written == [(one, hour), (other, hour)]
    server.api.clock.advance(HOUR_MS)
    for room_id in (one, one):
        say(server, room_id)
    assert written[2:] == [(one, hour + 1)]


def test_a_message_goes_through_when_its_hour_cannot_be_written_down(
    monkeypatch: pytest.MonkeyPatch, caplog: pytest.LogCaptureFixture
) -> None:
    server, [room_id] = with_rooms(1)

    async def broken(room_id: str, hour: int) -> None:
        raise RuntimeError("the database went away")

    with monkeypatch.context() as patched:
        patched.setattr(retention(server).store, "add_hour", broken)
        say(server, room_id)
    assert "could not write down the hour of an event (RuntimeError)" in caplog.text
    assert room_id not in caplog.text
    say(server, room_id)  # the next one is written down
    assert set(resolve(retention(server).store.oldest_hours())) == {room_id}


def test_the_hours_of_rooms_that_need_none_are_forgotten_after_a_day() -> None:
    server, [here, gone] = with_rooms(2)
    space = server.create_community("ann")
    announcements = rooms_by_kind(server, community_rooms(server, space))[RoomKind.ANNOUNCEMENT]
    part = retention(server)
    for room_id in (here, gone, announcements):
        say(server, room_id)
    resolve(server.api._hs.pagination.purge_room(gone, force=True))
    resolve(part.round())
    assert set(resolve(part.store.oldest_hours())) == {here, gone, announcements}
    server.api.clock.advance(DAY_MS)
    resolve(part.round())
    assert set(resolve(part.store.oldest_hours())) == {here}
