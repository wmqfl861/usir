# SPDX-License-Identifier: AGPL-3.0-only
"""After a restore, what this server lost of its communities comes back from the other servers
in them. Between two servers: tests/e2e/wp2/test_recovery.py."""

from __future__ import annotations

from collections.abc import Callable, Iterable
from typing import Any

import pytest
from synapse.api.errors import HttpResponseException, RequestSendFailed, SynapseError
from test_reconciler import (
    MINUTE,
    OWNER,
    channels,
    delete_ended,
    member_join,
    settings,
    write,
)
from twisted.internet import defer
from wp2_fakes import MAX_DEPTH, SERVICE, FakeEvent, Server, start_server

from usir_synapse.common.lost_rooms import TELL_AFTER_MS
from usir_synapse.common.testing import FakePolicy, resolve, started
from usir_synapse.community import START_PAUSE, plan
from usir_synapse.community import events as ev
from usir_synapse.community.catch_up import ANSWER_S
from usir_synapse.community.matrix import JOINT
from usir_synapse.community.reconciler import LOST_TRIES, Reconciler, _Action
from usir_synapse.community.reconciler import RETRY_MIN_MS as LOST_MIN_MS
from usir_synapse.community.recovery import (
    AHEAD_MS,
    COMMUNITY_CONCURRENCY,
    MAX_SERVERS,
    MOST_ASKED,
    PASS_S,
    RETRY_MAX_MS,
    RETRY_MIN_MS,
    SENDER_S,
    SERVERS_PER_CHANNEL,
)

HS1, HS2, HS3 = "hs1.usir.test", "hs2.usir.test", "hs3.usir.test"
RITA, SAM = f"@rita:{HS2}", f"@sam:{HS2}"
TOM = f"@tom:{HS3}"
#: What asking a server comes to: it may answer another time, or it has trouble with that room.
BUSY = RequestSendFailed(HttpResponseException(429, "", b"{}"), can_retry=True)
BROKEN = RequestSendFailed(HttpResponseException(500, "", b"{}"), can_retry=True)


def two_servers(**tunables: Any) -> tuple[Server, Server, str, dict[str, str]]:
    """A community of the first server with rita of the second in it. They reach each other,
    and have the same history of it."""
    here, there = start_server(HS1, **tunables), start_server(HS2, **tunables)
    space_id = here.create_community("owner")
    here.settle()
    rooms = channels(here, space_id)
    for room_id in (space_id, *rooms.values()):
        here.api.remote(RITA, RITA, room_id, "join")
    here.settle()
    there.api.login("rita")
    there.api.copy_rooms(here.api, [space_id, *rooms.values()])
    here.api._hs.others.up[HS2] = there.api
    there.api._hs.others.up[HS1] = here.api
    return here, there, space_id, rooms


def hears(server: Server, other: Server, *rooms: str) -> None:
    """Everything arrives that the other server has of these rooms and this one has not."""
    for room_id in rooms:
        for event in list(other.api.room(room_id).timeline):
            if event.event_id not in server.api.stored_events:
                server.api.sent(event)


def last(server: Server, room_id: str) -> FakeEvent:
    return server.api.room(room_id).timeline[-1]


def joins(server: Server, user_id: str, rooms: Iterable[str]) -> None:
    """Somebody of another server joins rooms of this one."""
    for room_id in rooms:
        server.api.remote(user_id, user_id, room_id, "join")
    server.settle()


def renames(server: Server, user_id: str, room_id: str, name: str = "新名字") -> FakeEvent:
    """A user of this server changes their name in a room."""
    content = {"displayname": name}
    return resolve(server.api.update_room_membership(user_id, user_id, room_id, "join", content))


def asked(server: Server, question: str = "make_join") -> list[tuple[str, str]]:
    """Whom this server asked for the latest events of which room, or something else."""
    questions = server.api._hs.others.asked
    return [(name, room_id) for name, what, room_id in questions if what == question]


def gaps(server: Server) -> list[str]:
    """Where Synapse merges two states of a room: before these events something is missing."""
    return server.api._hs.federation_events.gaps


def ten_before(server: Server, room_id: str) -> str:
    """Of the latest event of a room Synapse gets no more than the ten before it."""
    return server.api.room(room_id).timeline[-11].event_id


def same(one: Server, other: Server, *rooms: str) -> bool:
    """Whether two servers have the same history of these rooms, in the same order."""
    ids = [
        {room_id: [e.event_id for e in server.api.room(room_id).timeline] for room_id in rooms}
        for server in (one, other)
    ]
    return ids[0] == ids[1]


def behind(server: Server) -> list[str]:
    return [space_id for space_id, _ in resolve(server.community.store.behind())]


def memberships(server: Server, user_id: str, rooms: Iterable[str]) -> set[str | None]:
    return {server.api.room(room_id).membership(user_id) for room_id in rooms}


# -- what comes back ----------------------------------------------------------


def test_what_happened_since_the_backup_comes_back_from_the_other_server() -> None:
    here, there, space_id, rooms = two_servers()
    everywhere = [space_id, *rooms.values()]
    vic = member_join(here, space_id, "vic")
    here.settle()
    bring_back = here.back_up()
    joins(here, SAM, everywhere)
    resolve(here.api.update_room_membership(OWNER, vic, space_id, "ban"))
    here.settle()
    hears(there, here, *everywhere)

    here = bring_back()
    assert memberships(here, SAM, everywhere) == {"join"}
    assert memberships(here, vic, everywhere) == {"ban"}
    assert gaps(here) == []
    assert SAM not in {target for _, target, _, _ in here.api.membership_calls}
    # Nobody is asked again, and there is nothing left to do.
    assert behind(here) == [] and resolve(here.community.store.pending_spaces()) == []
    assert sorted(asked(here)) == sorted((HS2, room_id) for room_id in everywhere)
    assert resolve(here.community.recovery.before_pass(space_id)) == 0
    here.api.advance(TELL_AFTER_MS)
    assert told_about(here) == []
    hears(there, here, *everywhere)
    assert same(here, there, *everywhere)


def test_nothing_that_comes_in_makes_a_server_ask_that_was_not_restored() -> None:
    here, there, space_id, rooms = two_servers()
    for number in range(12):
        renames(there, RITA, space_id, f"第 {number} 个名字")
        there.api.message(RITA, rooms["general"])
        there.api.advance(10_000)
    here.api.sent(last(there, space_id))
    here.api.sent(last(there, rooms["general"]))
    here.settle()
    assert gaps(here) == [ten_before(there, room_id) for room_id in (space_id, rooms["general"])]
    assert asked(here) == asked(here, "backfill") == []


def mutes(server: Server, admin: str, space_id: str, user_id: str, content: Any) -> FakeEvent:
    """An admin of this server mutes somebody, or lifts that."""
    key = ev.mute_state_key(user_id)
    event = {"type": ev.MUTE, "state_key": key, "room_id": space_id, "sender": admin}
    return resolve(server.api.create_and_send_event_into_room({**event, "content": content}))


@pytest.mark.parametrize("much", [False, True])
def test_what_an_admin_elsewhere_changed_while_this_server_was_down_counts(much: bool) -> None:
    """If much happened, Synapse does not get the events, but the state after them."""
    here, there, space_id, rooms = two_servers()
    uma = member_join(here, space_id, "uma")
    write(here, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [RITA]})
    here.settle()
    until = {"v": 1, "until_ts": here.api.clock.now_ms + 3_600_000}
    here.api.remote_state(RITA, space_id, ev.MUTE, ev.mute_state_key(uma), until)
    here.settle()
    hears(there, here, space_id, *rooms.values())
    last(there, space_id).depth = MAX_DEPTH  # as somebody can make it
    mutes(there, RITA, space_id, uma, {})
    for number in range(12 if much else 3):
        renames(there, RITA, space_id, f"第 {number} 个名字")
    here.api.sent(last(there, space_id))
    here.settle()
    space, general = here.api.room(space_id), here.api.room(rooms["general"])
    assert bool(gaps(here)) is much
    assert space.content(ev.MUTE, ev.mute_state_key(uma)) == {}
    assert general.level(uma) == 0
    # What is decided after that counts as well.
    write(here, OWNER, space_id, ev.MUTE, until, ev.mute_state_key(uma))
    here.settle()
    assert space.content(ev.MUTE, ev.mute_state_key(uma)) == until
    assert general.level(uma) == -1


def test_of_two_changes_that_arrived_the_later_one_counts() -> None:
    """However deep they lie: that is what their servers say."""
    here, _, space_id, _ = two_servers()
    uma = member_join(here, space_id, "uma")
    write(here, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [RITA]})
    until = {"v": 1, "until_ts": here.api.clock.now_ms + 3_600_000}
    write(here, OWNER, space_id, ev.MUTE, until, ev.mute_state_key(uma))
    here.settle()
    here.api.remote_state(RITA, space_id, ev.MUTE, ev.mute_state_key(uma), {}).depth = 1
    here.settle()
    assert here.api.room(space_id).content(ev.MUTE, ev.mute_state_key(uma)) == {}


def test_what_was_decided_since_the_backup_is_judged_by_the_power_of_that_time() -> None:
    """rita was an admin for a while, and the owner is somebody else by now."""
    here, there, space_id, rooms = two_servers()
    everywhere = [space_id, *rooms.values()]
    uma, paul = member_join(here, space_id, "uma"), member_join(here, space_id, "paul")
    here.settle()
    bring_back = here.back_up()
    write(here, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [RITA]})
    here.settle()
    until = {"v": 1, "until_ts": here.api.clock.now_ms + 3_600_000}
    here.api.remote_state(RITA, space_id, ev.MUTE, ev.mute_state_key(uma), until)
    here.settle()
    write(here, OWNER, space_id, ev.ROLES, {"v": 1, "admins": []})
    here.settle()
    write(here, OWNER, space_id, ev.SETTINGS, settings(here, space_id, owner=paul))
    here.settle()
    hears(there, here, *everywhere)

    here = bring_back()
    space, general = here.api.room(space_id), here.api.room(rooms["general"])
    assert space.content(ev.MUTE, ev.mute_state_key(uma)) == until
    assert general.level(uma) == -1
    assert space.content(ev.SETTINGS)["owner"] == paul
    assert (space.level(paul), space.level(OWNER), space.level(RITA)) == (90, 0, 0)
    assert space.content(ev.STATUS)["rejected"] == []
    assert gaps(here) == []
    # From then on it counts again what somebody is now.
    with pytest.raises(SynapseError):
        here.api.remote_state(RITA, space_id, ev.MUTE, ev.mute_state_key(uma), {})


def test_an_event_counts_though_what_allowed_it_is_not_the_latest_any_more() -> None:
    """Only the last event of each kind is left to look at. The owner changed the settings again
    after paul was made the owner, and appointed the former one before that."""
    here, there, space_id, _ = two_servers()
    paul = member_join(here, space_id, "paul")
    here.settle()
    bring_back = here.back_up()
    write(here, OWNER, space_id, ev.SETTINGS, settings(here, space_id, owner=paul))
    here.settle()
    write(here, paul, space_id, ev.ROLES, {"v": 1, "admins": [OWNER]})
    here.settle()
    days = settings(here, space_id)["retention_days"] - 1
    write(here, paul, space_id, ev.SETTINGS, settings(here, space_id, retention_days=days))
    here.settle()
    hears(there, here, space_id)

    here = bring_back()
    space = here.api.room(space_id)
    assert space.content(ev.ROLES)["admins"] == [OWNER]
    assert space.content(ev.SETTINGS)["owner"] == paul
    assert (space.level(paul), space.level(OWNER)) == (90, 50)
    assert space.content(ev.STATUS)["rejected"] == []


def test_what_was_written_between_two_freezes_counts() -> None:
    """The backup is from the first of them."""
    here, there, space_id, _ = two_servers()
    uma = member_join(here, space_id, "uma")
    write(here, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [RITA]})
    here.settle()
    dissolves = here.api.clock.now_ms + 7 * 86_400_000
    resolve(here.community.freeze_community(space_id, dissolves))
    here.settle()
    hears(there, here, space_id)
    bring_back = here.back_up()
    resolve(here.community.unfreeze_community(space_id))
    here.settle()
    until = {"v": 1, "until_ts": here.api.clock.now_ms + 3_600_000}
    here.api.remote_state(RITA, space_id, ev.MUTE, ev.mute_state_key(uma), until)
    here.settle()
    resolve(here.community.freeze_community(space_id, dissolves))
    here.settle()
    hears(there, here, space_id)

    here = bring_back()
    space = here.api.room(space_id)
    assert space.content(ev.FROZEN)["frozen"] is True
    assert space.content(ev.MUTE, ev.mute_state_key(uma)) == until
    assert space.content(ev.STATUS)["rejected"] == []


def test_a_value_that_makes_no_sense_does_not_count_after_a_restore_either() -> None:
    """The server went down before it wrote over it."""
    here, there, space_id, _ = two_servers()
    write(here, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [RITA]})
    here.settle()
    hears(there, here, space_id)
    bring_back = here.back_up()
    owner_muted = {"v": 1, "until_ts": here.api.clock.now_ms + 3_600_000}
    here.api.remote_state(RITA, space_id, ev.MUTE, ev.mute_state_key(OWNER), owner_muted)
    there.api.sent(last(here, space_id))

    here = bring_back()
    space = here.api.room(space_id)
    assert space.content(ev.MUTE, ev.mute_state_key(OWNER)) == {}
    [rejected] = space.content(ev.STATUS)["rejected"]
    assert rejected["reason"] == "invalid_mute_target"


def test_an_appointment_counts_though_the_new_admin_left_since() -> None:
    """Otherwise the admins of the time of the backup would be back."""
    here, there, space_id, _ = two_servers()
    for user_id in (SAM, TOM):
        joins(here, user_id, [space_id])
    write(here, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [TOM]})
    here.settle()
    hears(there, here, space_id)
    bring_back = here.back_up()
    write(here, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [RITA]})
    here.api.remote(RITA, RITA, space_id, "leave")
    hears(there, here, space_id)

    here = bring_back()
    space = here.api.room(space_id)
    assert space.membership(RITA) == "leave"
    assert space.content(ev.ROLES)["admins"] == [RITA]
    assert (space.level(TOM), space.level(RITA)) == (0, 50)


def one_more(server: Server, space_id: str) -> str:
    """The room of a new channel."""
    listed = server.api.room(space_id).content(ev.CHANNELS)["channels"]
    late = {"key": "late", "name": "后来的", "kind": "chat", "order": 9}
    write(server, OWNER, space_id, ev.CHANNELS, {"v": 1, "channels": [*listed, late]})
    server.settle()
    return channels(server, space_id)["late"]


@pytest.mark.parametrize("there_is_someone_in_it", [True, False])
def test_a_channel_created_since_the_backup_comes_back(there_is_someone_in_it: bool) -> None:
    here, there, space_id, rooms = two_servers()
    bring_back = here.back_up()
    created = one_more(here, space_id)
    if there_is_someone_in_it:
        joins(here, RITA, [created])
        there.api.copy_rooms(here.api, [created])
    hears(there, here, space_id, *rooms.values())

    here = bring_back()
    assert (channels(here, space_id)["late"] == created) is there_is_someone_in_it
    room = here.api.room(channels(here, space_id)["late"])
    assert room.creator == SERVICE
    # Should this server stop before it wrote down which room it got back, it is the same one.
    row = next(r for r in resolve(here.community.store.channels(space_id)) if r.key == "late")
    resolve(here.community.store.set_channel_room(row.channel_id, None))
    here.community.recovery._came_back[space_id] = 1
    resolve(here.community.reconciler.run_full(space_id))
    assert channels(here, space_id)["late"] == room.room_id
    assert room.membership(OWNER) == "join"
    assert (room.membership(RITA) == "join") is there_is_someone_in_it


@pytest.mark.parametrize("it_works", [True, False])
def test_a_lost_channel_comes_back_through_a_server_that_is_in_it(it_works: bool) -> None:
    """rita's server is not. If joining through the other one fails, there is a new room."""
    here, there, space_id, rooms = two_servers()
    everywhere = [space_id, *rooms.values()]
    joins(here, TOM, everywhere)
    third = start_server(HS3)
    here.api._hs.others.up[HS3] = third.api
    bring_back = here.back_up()
    created = one_more(here, space_id)
    joins(here, TOM, [created])
    third.api.copy_rooms(here.api, [*everywhere, *([created] if it_works else [])])
    hears(there, here, *everywhere)

    here = bring_back()
    late = channels(here, space_id)["late"]
    assert (late == created) is it_works
    assert here.api.room(late).membership(OWNER) == "join"


def test_a_channel_that_came_back_is_as_old_as_it_was() -> None:
    """In an encrypted community only who was there before it is let in without an approver, who
    passes the keys on."""
    here, there, space_id, rooms = two_servers()
    write(here, OWNER, space_id, ev.SETTINGS, settings(here, space_id, join_mode="approval"))
    here.settle()
    hears(there, here, space_id, *rooms.values())
    bring_back = here.back_up()
    late = one_more(here, space_id)
    joins(here, RITA, [late])
    judy = member_join(here, space_id, "judy")
    here.settle()
    there.api.copy_rooms(here.api, [late])
    hears(there, here, space_id, *rooms.values())

    here = bring_back()
    assert channels(here, space_id)["late"] == late
    assert here.api.room(space_id).membership(judy) == "join"
    assert memberships(here, judy, [*rooms.values(), late]) == {None}
    [waiting] = here.api.room(space_id).content(ev.STATUS)["pending_invites"]
    assert waiting["user_id"] == judy and sorted(waiting["channels"]) == sorted([*rooms, "late"])


def test_a_community_that_is_gone_is_nobody_s_business() -> None:
    here, _, space_id, _ = two_servers()
    write(here, OWNER, space_id, ev.DISSOLVED, {"v": 1, "dissolved_ts": here.api.clock.now_ms})
    here.settle()
    here = here.back_up()()
    assert behind(here) == [] and asked(here) == []


# -- while nobody has answered ------------------------------------------------


def test_as_long_as_nobody_answers_a_restored_server_goes_on_with_what_it_has() -> None:
    here, there, space_id, rooms = two_servers()
    everywhere = [space_id, *rooms.values()]
    bring_back = here.back_up()
    joins(here, SAM, everywhere)
    hears(there, here, *everywhere)
    up = here.api._hs.others.up
    up.clear()

    here = bring_back()
    cat = member_join(here, space_id, "cat")
    everywhere.append(one_more(here, space_id))
    assert memberships(here, cat, everywhere) == {"join"}
    assert {*asked(here)} == {(HS2, space_id)}
    # It remembers that across a restart.
    here = here.restart()
    assert behind(here) == [space_id]
    up[HS2] = there.api
    here.api._hs.others.left_alone.clear()
    here.api.advance(RETRY_MAX_MS)
    here.settle()
    assert memberships(here, cat, everywhere) == {"join"}
    assert memberships(here, SAM, everywhere[:-1]) == {"join"}
    assert behind(here) == []


@pytest.mark.parametrize("much", [False, True])
def test_whom_only_a_channel_has_heard_of_is_left_alone_until_somebody_answers(much: bool) -> None:
    """sam came since the backup, vic was banned, and wes left: the space does not know that
    yet. If much happened in the channel, it has that from the state that the other server
    gives."""
    here, there, space_id, rooms = two_servers()
    everywhere, general = [space_id, *rooms.values()], rooms["general"]
    vic, wes = member_join(here, space_id, "vic"), member_join(here, space_id, "wes")
    here.settle()
    bring_back = here.back_up()
    joins(here, SAM, everywhere)
    resolve(here.api.update_room_membership(OWNER, vic, space_id, "ban"))
    resolve(here.api.update_room_membership(wes, wes, space_id, "leave"))
    here.settle()
    for number in range(12 if much else 0):
        renames(here, OWNER, general, f"第 {number} 个名字")
    hears(there, here, *everywhere)

    others = here.api._hs.others
    up = dict(others.up)
    others.up.clear()
    here = bring_back(horizon_ms=2_000)
    here.api._hs.others.up |= up
    calls = list(here.api.membership_calls)
    here.api.sent(there.api.message(SAM, general))
    here.settle(horizon_ms=2_000)
    resolve(here.community.reconciler.run_full(space_id))
    users = [SAM, vic, wes]
    assert bool(gaps(here)) is much
    assert [here.api.room(general).membership(user) for user in users] == ["join", "ban", "leave"]
    assert [here.api.room(space_id).membership(user) for user in users] == [None, "join", "join"]
    assert here.api.membership_calls == calls
    # They were asked just before that, and are again soon.
    assert asked(here) == [(HS2, space_id)]
    here.api.advance(RETRY_MIN_MS)
    here.settle(horizon_ms=2_000)
    assert [memberships(here, user, everywhere) for user in users] == [{"join"}, {"ban"}, {"leave"}]
    assert behind(here) == []


def test_who_was_banned_since_the_backup_stays_out_until_somebody_can_tell() -> None:
    """The server of tom is not in there any more, and says so. The channel has heard of the
    ban, and the other server, which knows it of the space as well, cannot be asked yet."""
    here, there, space_id, rooms = two_servers()
    everywhere = [space_id, *rooms.values()]
    joins(here, TOM, everywhere)
    hears(there, here, *everywhere)
    others = here.api._hs.others
    others.up[HS3] = start_server(HS3).api
    bring_back = here.back_up()
    resolve(here.api.update_room_membership(OWNER, TOM, space_id, "ban"))
    here.settle()
    hears(there, here, *everywhere)
    others.failing[HS2, "make_join", space_id] = BUSY
    here = bring_back(horizon_ms=2_000)
    assert memberships(here, TOM, everywhere) == {"join"}
    here.api.sent(there.api.message(RITA, rooms["general"]))
    resolve(here.community.reconciler.run_full(space_id))
    assert here.api.room(rooms["general"]).membership(TOM) == "ban"
    assert here.api.room(space_id).membership(TOM) == "join"
    others.failing.clear()
    others.left_alone.clear()
    here.api.advance(RETRY_MIN_MS)
    here.settle()
    assert memberships(here, TOM, everywhere) == {"ban"} and behind(here) == []


@pytest.mark.parametrize("the_space_is_back", [False, True])
def test_who_came_in_while_nobody_answered_is_not_out_of_a_channel_afterwards(
    the_space_is_back: bool,
) -> None:
    """Whoever let cat in is no admin any more when both sides meet, and a merge does without
    the join then. That comes with an event of this server's own, which it lost. The channel
    may come later than the space."""
    here, there, space_id, rooms = two_servers()
    bring_back = here.back_up()
    others = here.api._hs.others
    up = dict(others.up)
    if the_space_is_back:
        others.failing[HS2, "make_join", rooms["files"]] = BUSY
    else:
        others.up.clear()
    here = bring_back(horizon_ms=2_000)
    cat = member_join(here, space_id, "cat")
    here.settle(horizon_ms=2_000)
    key = ("m.room.member", cat)
    joined = {room_id: here.api.room(room_id).state[key] for room_id in rooms.values()}
    here.api.late(SERVICE, rooms["files"], {key: None})
    others.failing.clear()
    here.api._hs.others.up |= up
    here.api.clock.advance(RETRY_MIN_MS)
    here.api.sent(there.api.message(RITA, rooms["general"]))
    here.settle(horizon_ms=2_000)
    assert behind(here) == []
    assert {room_id: here.api.room(room_id).state[key] for room_id in joined} == joined


def test_whoever_comes_or_goes_after_the_restore_is_let_in_and_taken_out() -> None:
    """That the space knows. xia left just before the backup."""
    here, _, space_id, rooms = two_servers()
    everywhere = [space_id, *rooms.values()]
    vic, wes, xia = (member_join(here, space_id, name) for name in ("vic", "wes", "xia"))
    here.settle()
    resolve(here.api.update_room_membership(xia, xia, space_id, "leave"))
    bring_back = here.back_up()
    here.api._hs.others.up.clear()
    here = bring_back(horizon_ms=2_000)
    assert memberships(here, xia, everywhere) == {"leave"}
    cat = member_join(here, space_id, "cat")
    resolve(here.api.update_room_membership(OWNER, vic, space_id, "ban"))
    resolve(here.api.update_room_membership(wes, wes, space_id, "leave"))
    here.settle(horizon_ms=2_000)
    users = [cat, vic, wes]
    assert [memberships(here, user, everywhere) for user in users] == [{"join"}, {"ban"}, {"leave"}]
    resolve(here.api.update_room_membership(OWNER, vic, space_id, "unban"))
    member_join(here, space_id, "vic")
    resolve(here.api.update_room_membership(OWNER, cat, space_id, "ban"))
    here.settle(horizon_ms=2_000)
    assert [memberships(here, user, everywhere) for user in users] == [{"ban"}, {"join"}, {"leave"}]
    assert behind(here) == [space_id]


def test_they_are_asked_again_after_a_while_and_then_ever_less_often() -> None:
    here, there, space_id, rooms = two_servers()
    everywhere = [space_id, *rooms.values()]
    bring_back = here.back_up()
    joins(here, SAM, everywhere)
    hears(there, here, *everywhere)
    up = here.api._hs.others.up
    up.clear()
    here = bring_back(horizon_ms=2_000)
    others = here.api._hs.others
    assert asked(here) == [(HS2, space_id)] and others.left_alone == set()

    def until_they_are_asked() -> int:
        """Nothing that happens here in the meantime makes it ask. Synapse itself leaves a
        server alone for a while that did not answer, except the first time."""
        [again] = [c for c in here.api.delayed_calls if c.active() and "recovery" in str(c.desc)]
        others.left_alone.clear()
        others.asked.clear()
        resolve(here.community.reconciler.run_full(space_id))
        wait_ms = again.due_ms - here.api.clock.now_ms
        assert asked(here) == []
        here.api.advance(wait_ms)
        assert asked(here)[0] == (HS2, space_id)
        return wait_ms

    waits = [until_they_are_asked() for _ in range(10)]
    assert others.left_alone == {HS2}
    assert RETRY_MIN_MS - 2_000 <= waits[0] <= RETRY_MIN_MS
    assert waits[1:4] == [2 * RETRY_MIN_MS, 4 * RETRY_MIN_MS, 8 * RETRY_MIN_MS]
    assert waits[-2:] == [RETRY_MAX_MS, RETRY_MAX_MS]
    up[HS2] = there.api
    until_they_are_asked()
    here.settle()
    assert memberships(here, SAM, everywhere) == {"join"}
    assert behind(here) == []


def test_who_was_down_for_long_is_asked_when_they_say_something() -> None:
    """If others are being asked just then, it is soon after that."""
    here, there, space_id, rooms = two_servers()
    everywhere = [space_id, *rooms.values()]
    bring_back = here.back_up()
    joins(here, SAM, everywhere)
    hears(there, here, *everywhere)
    up = here.api._hs.others.up
    up.clear()
    here = bring_back(horizon_ms=2_000)
    for wait_ms in (RETRY_MIN_MS, 2 * RETRY_MIN_MS, 4 * RETRY_MIN_MS):
        here.api.advance(wait_ms)
    others = here.api._hs.others
    others.silent.add("make_join")
    others.left_alone.clear()
    here.api.advance(8 * RETRY_MIN_MS)
    up[HS2] = there.api
    here.api.sent(there.api.message(RITA, rooms["files"]))
    del up[HS2]
    others.answer_now()
    assert behind(here) == [space_id]
    up[HS2] = there.api
    here.api.advance(RETRY_MIN_MS)
    here.settle(horizon_ms=2_000)
    assert memberships(here, SAM, everywhere) == {"join"}
    assert behind(here) == []


def test_nobody_is_asked_again_while_they_are_being_asked() -> None:
    """Neither for what comes in, nor by the reconciler, nor when it is time to ask again."""
    here, there, space_id, rooms = two_servers()
    cat = member_join(here, space_id, "cat")
    here.settle()
    here = here.back_up()(horizon_ms=-1)  # the reconciler has not run yet
    others = here.api._hs.others
    others.silent.add("make_join")

    def says_something() -> None:
        here.api.sent(there.api.message(RITA, rooms["files"]))

    says_something()
    says_something()
    waiting = started(here.community.reconciler.run_full(space_id))
    assert asked(here) == [(HS2, space_id)] and not waiting.called
    up, others.up = others.up, {}
    others.answer_now()
    assert waiting.called
    here.settle(horizon_ms=2_000)
    here.api.clock.advance(RETRY_MIN_MS)
    others.silent.add("make_join")
    says_something()
    here.api.advance(1)
    assert len(asked(here)) == 2
    # Everything is looked at when that is over, though no pass waited for it.
    del here.api.room(rooms["files"]).state["m.room.member", cat]
    others.up = up
    others.answer_now()
    here.settle()
    assert here.api.room(rooms["files"]).membership(cat) == "join"
    assert behind(here) == [] and resolve(here.community.store.pending_spaces()) == []


def test_a_server_that_synapse_took_for_down_is_asked_once_after_a_start() -> None:
    here, there, space_id, rooms = two_servers()
    everywhere = [space_id, *rooms.values()]
    bring_back = here.back_up()
    joins(here, SAM, everywhere)
    hears(there, here, *everywhere)
    here = bring_back(left_alone={HS2})
    assert memberships(here, SAM, everywhere) == {"join"}


def test_if_nobody_else_is_known_here_it_waits_to_hear_from_somebody(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    here = start_server(HS1)
    space_id = here.create_community("owner")
    here.settle()
    everywhere = [space_id, *channels(here, space_id).values()]
    bring_back = here.back_up()
    joins(here, SAM, everywhere)
    there = start_server(HS2)
    there.api.login("sam")
    there.api.copy_rooms(here.api, everywhere)
    here.api._hs.others.up[HS2] = there.api

    came_back: list[str] = []
    monkeypatch.setattr(Reconciler, "came_back", lambda _, space, __: came_back.append(space))
    here = bring_back()
    here.api.advance(2 * RETRY_MAX_MS)
    assert asked(here) == came_back == [] and behind(here) == [space_id]
    assert not [c for c in here.api.delayed_calls if c.active() and "recovery" in str(c.desc)]
    monkeypatch.undo()
    here.api.sent(there.api.message(SAM, everywhere[1]))
    here.settle()
    assert memberships(here, SAM, everywhere) == {"join"}
    assert behind(here) == []


def test_a_channel_comes_back_that_only_a_server_has_which_was_not_known_yet() -> None:
    """Nobody from elsewhere was in the community when the backup was made. If there were a new
    room for the channel, the other server would delete the one with the messages."""
    here = start_server(HS1)
    space_id = here.create_community("owner")
    here.settle()
    bring_back = here.back_up()
    created = one_more(here, space_id)
    everywhere = [space_id, *channels(here, space_id).values()]
    joins(here, SAM, everywhere)
    there = start_server(HS2)
    there.api.login("sam")
    there.api.copy_rooms(here.api, everywhere)
    here.api._hs.others.up[HS2] = there.api

    here = bring_back()
    here.api.sent(there.api.message(SAM, channels(there, space_id)["general"]))
    here.settle()
    assert channels(here, space_id)["late"] == created
    assert memberships(here, SAM, everywhere) == memberships(here, OWNER, everywhere) == {"join"}
    assert behind(here) == []


def came_after_the_backup(known_as: str) -> tuple[Server, Server, list[str], Any]:
    """sam, of a server with nobody else in the community, came in after the backup. At that time
    the space named them all the same."""
    here = start_server(HS1)
    space_id = here.create_community("owner")
    here.settle()
    everywhere = [space_id, *channels(here, space_id).values()]
    if known_as == "leave":
        joins(here, SAM, everywhere)
        here.api.remote(SAM, SAM, space_id, "leave")
        here.settle()
    else:
        resolve(here.api.update_room_membership(OWNER, SAM, space_id, known_as))
    bring_back = here.back_up()
    joins(here, SAM, everywhere)
    there = start_server(HS2)
    there.api.login("sam")
    there.api.copy_rooms(here.api, everywhere)
    here.api._hs.others.up[HS2] = there.api
    return here, there, everywhere, bring_back


def told_about(server: Server) -> list[str]:
    """The rooms in which something was written only for others to ask for what came before."""
    events = server.api.stored_events.values()
    return sorted(event.room_id for event in events if event.type == JOINT)


@pytest.mark.parametrize("known_as", ["invite", "leave"])
def test_whom_the_space_only_names_may_have_come_in_since_the_backup(known_as: str) -> None:
    """Nobody writes there: nothing that is written here gets to them, before it is known that
    they came."""
    here, there, everywhere, bring_back = came_after_the_backup(known_as)
    here = bring_back()
    assert memberships(here, SAM, everywhere) == {"join"}
    assert sorted(asked(here)) == sorted((HS2, room_id) for room_id in everywhere)
    assert behind(here) == [] and gaps(here) == []
    # What came last is known there: they have sent it themselves.
    here.api.advance(TELL_AFTER_MS)
    assert told_about(here) == []
    assert same(here, there, *everywhere)


def test_what_was_written_before_it_was_known_that_somebody_came_gets_to_them() -> None:
    here, there, everywhere, bring_back = came_after_the_backup("invite")
    up = here.api._hs.others.up
    up.clear()
    here = bring_back(horizon_ms=2_000)
    cat = member_join(here, everywhere[0], "cat")
    here.settle(horizon_ms=2_000)
    wrote = {room_id: here.api.message(cat, room_id).event_id for room_id in everywhere}
    up[HS2] = there.api
    here.api._hs.others.left_alone.clear()
    here.api.advance(RETRY_MIN_MS)
    back_ms = here.api.clock.now_ms
    here.settle(horizon_ms=1_000)
    assert memberships(here, SAM, everywhere) == memberships(here, cat, everywhere) == {"join"}
    assert behind(here) == [] and told_about(here) == []
    *quiet, busy = everywhere
    goes_on = here.api.message(cat, busy)  # Synapse sends them that by itself
    here.api.advance(back_ms + TELL_AFTER_MS - here.api.clock.now_ms)
    assert told_about(here) == sorted(quiet)
    for room_id, event_id in wrote.items():
        end = last(here, room_id)
        assert event_id in end.follows and len(end.follows) == 2
    assert last(here, busy) == goes_on
    here.settle()
    assert len(told_about(here)) == len(quiet)


def test_that_somebody_cannot_be_told_something_is_no_harm(
    caplog: pytest.LogCaptureFixture,
) -> None:
    here, there, everywhere, bring_back = came_after_the_backup("invite")
    up = here.api._hs.others.up
    up.clear()
    here = bring_back(horizon_ms=2_000)
    member_join(here, everywhere[0], "cat")
    here.settle(horizon_ms=2_000)
    up[HS2] = there.api
    here.api._hs.others.left_alone.clear()
    here.api._hs.event_creation._send_dummy_event_after_room_join = None  # type: ignore
    here.api.advance(RETRY_MIN_MS)
    here.settle()
    assert memberships(here, SAM, everywhere) == {"join"} and behind(here) == []
    assert "could not send what was written meanwhile: TypeError" in caplog.text


def test_a_server_whose_answer_could_not_be_used_is_asked_again() -> None:
    """Synapse may not have been able to check it just then."""
    here, there, everywhere, bring_back = came_after_the_backup("invite")
    up = here.api._hs.others.up
    up.clear()
    here = bring_back(horizon_ms=2_000)
    up[HS2] = there.api
    here.api._hs.others.left_alone.clear()
    taking = here.api._hs.federation_events
    taking.refused = {event.event_id for r in everywhere for event in there.api.room(r).timeline}
    here.api.advance(RETRY_MIN_MS)
    here.settle(horizon_ms=2_000)
    assert behind(here) == [everywhere[0]] and here.community.recovery.behind(everywhere[0])
    taking.refused = set()
    here.api.advance(2 * RETRY_MIN_MS)
    here.settle()
    assert memberships(here, SAM, everywhere) == {"join"} and behind(here) == []


def test_a_server_that_nobody_came_from_is_asked_once() -> None:
    """Until it sends something. The one that is in there is asked until it answers."""
    here, there, space_id, _ = two_servers()
    resolve(here.api.update_room_membership(OWNER, TOM, space_id, "invite"))
    here.settle()
    hears(there, here, space_id)
    third = start_server(HS3)
    third.api.login("tom")
    others = here.api._hs.others
    others.up = {HS3: third.api}
    here = here.back_up()(horizon_ms=2_000)
    assert asked(here) == [(HS2, space_id), (HS3, space_id)]
    for wait_ms in (RETRY_MIN_MS, 2 * RETRY_MIN_MS, 4 * RETRY_MIN_MS):
        here.api._hs.others.asked.clear()
        here.api._hs.others.left_alone.clear()
        here.api.advance(wait_ms)
        assert asked(here) == [(HS2, space_id)]
    renames(there, RITA, space_id)
    third.api.copy_rooms(there.api, [space_id])
    here.api._hs.others.asked.clear()
    coming = started(here.api.receive(third.api.join_copy(TOM, space_id)))
    here.api.advance(RETRY_MIN_MS)
    assert asked(here)[0] == (HS3, space_id) and coming.called
    here.settle()
    assert here.api.room(space_id).membership(TOM) == "join"


def test_a_server_whose_people_have_left_since_is_not_asked_about_channels() -> None:
    here, there, space_id, rooms = two_servers()
    everywhere = [space_id, *rooms.values()]
    joins(here, TOM, everywhere)
    third = start_server(HS3)
    third.api.copy_rooms(here.api, everywhere)
    here.api._hs.others.up[HS3] = third.api
    bring_back = here.back_up()
    for room_id in everywhere:
        here.api.remote(TOM, TOM, room_id, "leave")
    hears(there, here, *everywhere)
    here = bring_back()
    assert sorted(about_channels(here, space_id)) == sorted((HS2, r) for r in rooms.values())
    assert memberships(here, TOM, everywhere) == {"leave"} and behind(here) == []


def test_that_a_community_was_dissolved_ends_the_asking() -> None:
    here, _, space_id, _ = two_servers()
    here.api._hs.others.up.clear()
    here = here.back_up()(horizon_ms=2_000)
    write(here, OWNER, space_id, ev.DISSOLVED, {"v": 1, "dissolved_ts": here.api.clock.now_ms})
    here.settle(horizon_ms=2_000)
    asked_before = len(asked(here))
    here.settle(horizon_ms=2 * RETRY_MAX_MS)
    assert len(asked(here)) == asked_before
    assert not here.community.recovery.unfinished(space_id)


# -- who came in since the backup, and who only after the restore --------------


def came_since(*, with_a_channel: bool = True) -> tuple[Server, Server, list[str], Any]:
    """Nobody from elsewhere was in the community when the backup was made. Since then cat of
    this server and sam of another one came in, and there is one more channel."""
    here = start_server(HS1)
    space_id = here.create_community("owner")
    here.settle()
    bring_back = here.back_up()
    member_join(here, space_id, "cat")
    if with_a_channel:
        one_more(here, space_id)
    everywhere = [space_id, *channels(here, space_id).values()]
    joins(here, SAM, everywhere)
    there = start_server(HS2)
    there.api.login("sam")
    there.api.copy_rooms(here.api, everywhere)
    here.api._hs.others.up[HS2] = there.api
    return here, there, everywhere, bring_back


def tom_comes_in(here: Server, space_id: str) -> Server:
    """Through this server, after the restore: his need not be asked, and nothing waits."""
    everywhere = [space_id, *channels(here, space_id).values()]
    joins(here, TOM, everywhere)
    third = start_server(HS3)
    third.api.login("tom")
    third.api.copy_rooms(here.api, everywhere)
    here.api._hs.others.up[HS3] = third.api
    assert HS3 not in {name for name, _ in asked(here)}
    assert memberships(here, TOM, everywhere) == {"join"}
    return third


def about_the_space(server: Server, space_id: str) -> list[str]:
    return [name for name, room_id in asked(server) if room_id == space_id]


def taken_out(server: Server) -> set[str]:
    return {target for _, target, _, action in server.api.membership_calls if action == "kick"}


@pytest.mark.parametrize("in_the_space", [False, True])
def test_who_came_since_the_backup_stays_though_a_newcomer_is_heard_of_first(
    in_the_space: bool,
) -> None:
    """The server of tom, who came after the restore, knows no more than this one. That of sam
    does, as soon as anything comes from there."""
    here, there, everywhere, bring_back = came_since()
    space_id, late = everywhere[0], channels(there, everywhere[0])["late"]
    here = bring_back()
    tom_comes_in(here, space_id)
    assert behind(here) == [space_id] and not here.community.recovery.behind(space_id)
    if in_the_space:
        here.api.sent(renames(there, SAM, space_id))
    else:
        here.api.sent(there.api.message(SAM, channels(there, space_id)["general"]))
    here.settle()
    assert about_the_space(here, space_id) == [HS2]
    assert channels(here, space_id)["late"] == late
    for user in (SAM, "@cat:hs1.usir.test", OWNER):
        assert memberships(here, user, everywhere) == {"join"}
    assert taken_out(here) == set() and behind(here) == []


def test_a_newcomer_s_server_does_not_answer_for_one_that_was_there() -> None:
    """That one cannot be asked at first. There is a new channel since the backup."""
    here, there, space_id, _ = two_servers()
    bring_back = here.back_up()
    created = one_more(here, space_id)
    here.api.remote(RITA, RITA, created, "join")
    there.api.copy_rooms(here.api, [created])
    hears(there, here, space_id)
    here.api._hs.others.failing[HS2, "make_join", space_id] = BUSY
    here = bring_back(horizon_ms=2_000)
    tom_comes_in(here, space_id)
    here.api.advance(RETRY_MAX_MS)
    assert {*about_the_space(here, space_id)} == {HS2}
    assert here.community.recovery.behind(space_id)
    here.api._hs.others.failing.clear()
    here.api._hs.others.left_alone.clear()
    here.api.advance(RETRY_MAX_MS)
    here.settle()
    assert channels(here, space_id)["late"] == created and behind(here) == []


def test_a_server_that_was_there_is_asked_for_as_long_as_it_takes() -> None:
    """Though it sent something right after the start, and could not be asked just then."""
    here, there, space_id, rooms = two_servers()
    everywhere = [space_id, *rooms.values()]
    bring_back = here.back_up()
    joins(here, SAM, everywhere)
    hears(there, here, *everywhere)
    here = bring_back(horizon_ms=-1)  # the reconciler has not run yet
    others = here.api._hs.others
    others.failing[HS2, "make_join", space_id] = BUSY
    new_name = started(here.api.receive(renames(there, RITA, space_id)))
    here.api.advance(3 * AHEAD_MS)
    assert new_name.called and here.community.recovery.behind(space_id)
    others.failing.clear()
    others.left_alone.clear()
    here.api.advance(RETRY_MAX_MS)
    here.settle()
    assert memberships(here, SAM, everywhere) == {"join"} and behind(here) == []


def test_who_sends_something_while_the_asking_begins_is_asked_as_well(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    here, there, everywhere, bring_back = came_since()
    space_id = everywhere[0]
    here = bring_back(horizon_ms=-1)  # the reconciler has not run yet
    looked_up: defer.Deferred[list[str]] = defer.Deferred()
    monkeypatch.setattr(here.community.recovery, "_known_before", lambda *_: looked_up)
    waiting = started(here.community.reconciler.run_full(space_id))
    new_name = started(here.api.receive(renames(there, SAM, space_id)))
    assert asked(here) == [] and not waiting.called and not new_name.called
    up = here.api._hs.others.up
    up.clear()
    looked_up.callback([])
    here.settle(horizon_ms=2_000)
    assert about_the_space(here, space_id) == [HS2] and not new_name.called
    up[HS2] = there.api
    here.api.advance(RETRY_MIN_MS)
    here.settle()
    assert new_name.called and behind(here) == []
    assert memberships(here, SAM, everywhere) == {"join"}


@pytest.mark.parametrize("since_the_backup", [False, True])
def test_one_of_its_people_is_enough_for_a_server_to_be_asked_after_a_start(
    since_the_backup: bool,
) -> None:
    """rita took another name after the restore, when her server could not be asked. sam was
    there already at the time of the backup, or is known here by the state of the space that
    their server gave with that."""
    here, there, space_id, _ = two_servers()
    bring_back = here.back_up()
    joins(here, SAM, [space_id])
    if not since_the_backup:
        bring_back = here.back_up()
    hears(there, here, space_id)
    others = here.api._hs.others
    others.failing[HS2, "make_join", space_id] = BUSY
    here = bring_back(horizon_ms=2_000)
    names = [f"第 {number} 个名字" for number in range(12 if since_the_backup else 1)]
    *_, new_name = [renames(there, RITA, space_id, name) for name in names]
    coming = started(here.api.receive(new_name))
    time_until(here, lambda: bool(coming.called), 20 * RETRY_MIN_MS)
    assert here.api.room(space_id).membership(SAM) == "join"
    assert gaps(here) == ([ten_before(there, space_id)] if since_the_backup else [])
    assert behind(here) == [space_id]
    others.failing.clear()
    others.left_alone.clear()
    here = here.restart()
    assert about_the_space(here, space_id) == [HS2] and behind(here) == []


def test_what_a_newcomer_s_server_sends_does_not_end_the_asking() -> None:
    """tom wrote twice, and only the second message is here. As far as anybody can see from
    that, his server may know more: it is asked once."""
    here, there, everywhere, bring_back = came_since()
    space_id = everywhere[0]
    here = bring_back()
    third = tom_comes_in(here, space_id)
    general = channels(here, space_id)["general"]
    for _ in range(2):
        third.api.message(TOM, general)
        here.api.sent(third.api.message(TOM, general))
        here.settle()
    assert about_the_space(here, space_id) == [HS3] and behind(here) == [space_id]
    here.api.sent(there.api.message(SAM, general))
    here.settle()
    assert memberships(here, SAM, everywhere) == {"join"} and taken_out(here) == set()
    assert about_the_space(here, space_id) == [HS3, HS2] and behind(here) == []


def test_one_that_was_there_is_enough_among_those_who_answer() -> None:
    here, there, everywhere, bring_back = came_since()
    space_id = everywhere[0]
    here = bring_back()
    third = tom_comes_in(here, space_id)
    general = channels(here, space_id)["general"]
    others = here.api._hs.others
    others.failing |= {(name, "make_join", space_id): BUSY for name in (HS2, HS3)}
    third.api.message(TOM, general)
    for server, user in ((third, TOM), (there, SAM)):
        here.api.sent(server.api.message(user, general))
    here.settle(horizon_ms=2_000)
    others.failing.clear()
    others.asked.clear()
    here.api.advance(RETRY_MIN_MS)
    here.settle()
    assert {*about_the_space(here, space_id)} == {HS2, HS3}
    assert memberships(here, SAM, everywhere) == {"join"} and behind(here) == []


def test_what_a_newcomer_s_server_has_heard_by_now_counts() -> None:
    """sam wrote to it as well, and then his own server went down for good."""
    here, there, everywhere, bring_back = came_since(with_a_channel=False)
    space_id = everywhere[0]
    here = bring_back()
    third = tom_comes_in(here, space_id)
    hears(third, there, *everywhere)
    here.api._hs.others.up.pop(HS2)
    here.api.sent(third.api.message(TOM, channels(here, space_id)["general"]))
    here.settle()
    for user in (SAM, "@cat:hs1.usir.test"):
        assert memberships(here, user, everywhere) == {"join"}
    assert taken_out(here) == set() and behind(here) == [space_id]


def test_nobody_is_taken_out_of_a_channel_before_their_server_was_asked() -> None:
    """It could not be when sam wrote something. Then this server started once more: it knows
    him and cat from the channel, and has not heard from his server."""
    here, there, everywhere, bring_back = came_since()
    space_id, general = everywhere[0], channels(there, everywhere[0])["general"]
    here = bring_back()
    tom_comes_in(here, space_id)
    others = here.api._hs.others
    others.failing[HS2, "make_join", space_id] = BUSY
    here.api.sent(there.api.message(SAM, general))
    here.settle(horizon_ms=2_000)
    known = [here.api.room(general).membership(user) for user in (SAM, "@cat:hs1.usir.test")]
    assert known == ["join", "join"] and memberships(here, SAM, [space_id]) == {None}
    here = here.restart()
    assert HS2 in about_the_space(here, space_id) and taken_out(here) == set()
    others = here.api._hs.others
    others.failing.clear()
    others.left_alone.clear()
    here.api.advance(8 * RETRY_MIN_MS)
    here.settle()
    for user in (SAM, "@cat:hs1.usir.test"):
        assert memberships(here, user, everywhere) == {"join"}
    assert taken_out(here) == set() and behind(here) == []


@pytest.mark.parametrize("blocked", [False, True])
def test_who_is_in_a_channel_without_being_in_the_space_is_taken_out(blocked: bool) -> None:
    """If their server says so, or nobody would ask it."""
    here, there, everywhere, bring_back = came_since()
    space_id, general = everywhere[0], channels(there, everywhere[0])["general"]
    del there.api.rooms[space_id]
    here = bring_back()
    if blocked:
        policy = FakePolicy()
        policy.blocked_servers.add(HS2)
        here.module.ctx.policy.install(policy, owner="test")
    here.api.sent(there.api.message(SAM, general))
    here.settle(horizon_ms=2_000)
    assert here.api.room(general).membership(SAM) == "leave"
    assert about_the_space(here, space_id) == ([] if blocked else [HS2])
    assert not here.community.recovery.behind(space_id)


def test_if_their_server_does_not_answer_for_an_hour_they_are_taken_out() -> None:
    """And then it is not asked any more until it sends something to the space."""
    here, there, everywhere, bring_back = came_since(with_a_channel=False)
    space_id, general = everywhere[0], channels(there, everywhere[0])["general"]
    here = bring_back()
    others = here.api._hs.others
    others.failing[HS2, "make_join", space_id] = BUSY
    here.api.sent(there.api.message(SAM, general))
    took_ms = time_until(
        here, lambda: here.api.room(general).membership(SAM) == "leave", 2 * AHEAD_MS
    )
    assert took_ms >= AHEAD_MS
    questions = about_the_space(here, space_id)
    assert set(questions) == {HS2} and 8 <= len(questions) <= 10
    here.api.sent(there.api.message(SAM, general))
    here.api.advance(2 * RETRY_MAX_MS)
    assert about_the_space(here, space_id) == questions
    others.failing.clear()
    here.api.sent(renames(there, SAM, space_id))
    here.settle()
    assert memberships(here, SAM, [space_id]) == {"join"} and behind(here) == []


def test_nobody_hurries_while_it_is_for_others_to_tell_more(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """Nobody else was in there, and maybe nobody ever tells anything. So a look at every
    community leaves Synapse time after this one as well."""
    here = start_server(HS1)
    space_id = here.create_community("owner")
    here.settle()
    bring_back = here.back_up()

    async def takes_a_while(self: Reconciler, space_id: str, **options: Any) -> None:
        here.api.clock.advance(100)

    def all_passes_ms() -> int:
        began_ms = here.api.clock.now_ms
        with monkeypatch.context() as patch:
            patch.setattr(Reconciler, "run_full", takes_a_while)
            resolve(here.community.full_passes())
        return here.api.clock.now_ms - began_ms

    here = bring_back(horizon_ms=-1)  # nobody has been looked for yet
    assert behind(here) == [space_id] and all_passes_ms() == 100
    here = bring_back()
    assert behind(here) == [space_id] and all_passes_ms() == 100 + START_PAUSE * 100


def test_if_something_goes_wrong_all_of_it_is_done_once_more(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    here, there, everywhere, bring_back = came_since()
    space_id = everywhere[0]
    here = bring_back()

    async def fails(room_id: str) -> list[str]:
        raise RuntimeError

    with monkeypatch.context() as patch:
        patch.setattr(here.community.recovery, "_rooms_with", fails)
        here.api.sent(there.api.message(SAM, channels(there, space_id)["general"]))
        here.settle(horizon_ms=2_000)
        assert here.community.recovery.behind(space_id)
    here.api.advance(RETRY_MIN_MS)
    here.settle()
    assert memberships(here, SAM, everywhere) == {"join"} and behind(here) == []


# -- while nobody can tell about a channel ------------------------------------


def about_channels(server: Server, space_id: str) -> list[tuple[str, str]]:
    """Whom it asked about which channel since this was looked at the last time."""
    questions = [(name, room_id) for name, room_id in asked(server) if room_id != space_id]
    server.api._hs.others.asked.clear()
    return questions


def questions_after(server: Server, wait_ms: int, space_id: str) -> list[tuple[str, str]]:
    """Whom it asks about which channel once this time is over; it asks nobody before that."""
    server.api.advance(wait_ms - 2_000)  # how long it took to start
    assert about_channels(server, space_id) == []
    server.api.advance(2_000)
    return about_channels(server, space_id)


@pytest.mark.parametrize("question", ["make_join", "backfill"])
def test_a_channel_that_nobody_told_about_is_asked_about_again(question: str) -> None:
    """Only this one, first after a while and then ever less often. What is back does not wait
    for it."""
    here, there, space_id, rooms = two_servers()
    general, back = rooms["general"], [space_id, rooms["announcements"], rooms["files"]]
    vic = member_join(here, space_id, "vic")
    here.settle()
    bring_back = here.back_up()
    joins(here, SAM, [*back, general])
    renames(here, OWNER, general)
    resolve(here.api.update_room_membership(OWNER, vic, space_id, "ban"))
    here.settle()
    hears(there, here, *back, general)

    failing = here.api._hs.others.failing
    failing[HS2, question, general] = BUSY
    here = bring_back(horizon_ms=2_000)
    assert sorted(about_channels(here, space_id)) == sorted((HS2, r) for r in rooms.values())
    assert memberships(here, SAM, back) == {"join"}
    assert memberships(here, vic, [*back, general]) == {"ban"}
    assert behind(here) == [space_id]
    for wait_ms in (RETRY_MIN_MS, 2 * RETRY_MIN_MS, 4 * RETRY_MIN_MS):
        assert questions_after(here, wait_ms, space_id) == [(HS2, general)]
    # Nothing waits for that. Who does not belong in there has to go, as ever.
    here.api._hs.others.silent.add("make_join")
    assert questions_after(here, 8 * RETRY_MIN_MS, space_id) == [(HS2, general)]
    third = start_server(HS3)
    third.api.copy_rooms(here.api, [general])
    here.api.sent(third.api.join_copy(TOM, general))
    assert memberships(here, TOM, [general]) == {"join"}
    resolve(here.community.reconciler.run_full(space_id))
    assert memberships(here, TOM, [general]) == {"leave"}
    here.api._hs.others.answer_now()
    failing.clear()
    assert last(there, general).event_id not in here.api.stored_events
    # Somebody sent something meanwhile, so that it is soon this time.
    assert questions_after(here, RETRY_MIN_MS, space_id) == [(HS2, general)]
    assert last(there, general).event_id in here.api.stored_events
    here.settle(horizon_ms=2 * RETRY_MAX_MS)
    assert memberships(here, SAM, [general]) == {"join"}
    assert about_channels(here, space_id) == []
    assert behind(here) == [] and resolve(here.community.store.pending_spaces()) == []


def test_what_came_back_in_a_channel_is_looked_at_though_another_is_left(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    here, there, space_id, rooms = two_servers()
    everywhere = [space_id, *rooms.values()]
    bring_back = here.back_up()
    joins(here, SAM, everywhere)
    hears(there, here, *everywhere)
    failing = here.api._hs.others.failing
    failing |= {(HS2, "make_join", rooms[key]): BUSY for key in ("general", "files")}
    here = bring_back(horizon_ms=2_000)
    assert {*about_channels(here, space_id)} == {(HS2, room_id) for room_id in rooms.values()}
    came_back: list[list[str]] = []
    monkeypatch.setattr(Reconciler, "came_back", lambda _, __, rooms: came_back.append([*rooms]))
    del failing[HS2, "make_join", rooms["files"]]
    assert {*questions_after(here, RETRY_MIN_MS, space_id)} == {
        (HS2, rooms["general"]),
        (HS2, rooms["files"]),
    }
    assert came_back == [[rooms["files"]]] and behind(here) == [space_id]


def test_a_server_that_does_not_hand_out_the_space_did_not_tell_about_it() -> None:
    """It said that there is something new. If the space comes back only after a long time, that
    does not make it any longer for the channels."""
    here, there, space_id, rooms = two_servers()
    everywhere = [space_id, *rooms.values()]
    bring_back = here.back_up()
    joins(here, SAM, everywhere)
    hears(there, here, *everywhere)
    failing = here.api._hs.others.failing
    failing[HS2, "backfill", space_id] = BUSY
    here = bring_back(horizon_ms=2_000)
    for wait_ms in (RETRY_MIN_MS, 2 * RETRY_MIN_MS, 4 * RETRY_MIN_MS):
        assert behind(here) == [space_id] and here.community.recovery.behind(space_id)
        here.api._hs.others.left_alone.clear()
        assert questions_after(here, wait_ms, space_id) == []
    del failing[HS2, "backfill", space_id]
    failing[HS2, "make_join", rooms["files"]] = BUSY
    here.api._hs.others.left_alone.clear()
    assert (HS2, rooms["general"]) in questions_after(here, 8 * RETRY_MIN_MS, space_id)
    here.settle(horizon_ms=2_000)
    failing.clear()
    assert questions_after(here, RETRY_MIN_MS, space_id) == [(HS2, rooms["files"])]
    here.settle()
    assert memberships(here, SAM, everywhere) == {"join"}
    assert behind(here) == []


def test_it_comes_to_an_end_when_the_others_know_nothing_of_a_channel_after_all() -> None:
    here, _, space_id, rooms = two_servers()
    failing = here.api._hs.others.failing
    failing[HS2, "make_join", rooms["general"]] = BUSY
    here = here.back_up()(horizon_ms=2_000)
    assert behind(here) == [space_id]
    failing[HS2, "make_join", rooms["general"]] = BROKEN
    here.settle()
    assert behind(here) == [] and resolve(here.community.store.pending_spaces()) == []


def test_a_channel_with_which_the_other_server_has_trouble_does_not_hold_up_the_rest() -> None:
    """It would answer the same the next time. The channel stays as it was at the time of the
    backup, and the members follow the space."""
    here, there, space_id, rooms = two_servers()
    vic = member_join(here, space_id, "vic")
    here.settle()
    bring_back = here.back_up()
    resolve(here.api.update_room_membership(OWNER, vic, space_id, "ban"))
    here.settle()
    hears(there, here, space_id, *rooms.values())
    here.api._hs.others.failing[HS2, "make_join", rooms["general"]] = BROKEN
    here = bring_back()
    assert sorted(about_channels(here, space_id)) == sorted((HS2, r) for r in rooms.values())
    assert same(here, there, space_id, rooms["announcements"], rooms["files"])
    assert memberships(here, vic, [space_id, *rooms.values()]) == {"ban"}
    assert behind(here) == [] and resolve(here.community.store.pending_spaces()) == []


def more_servers(here: Server, there: Server, space_id: str, number: int) -> dict[str, Server]:
    """Servers that came into the space of ``two_servers`` after the second one, which knows of
    them. They reach the first one."""
    more = {f"more{n}.usir.test": start_server(f"more{n}.usir.test") for n in range(number)}
    for name in more:
        joins(here, f"@bot:{name}", [space_id])
    for name, server in more.items():
        server.api.copy_rooms(here.api, [space_id])
        here.api._hs.others.up[name] = server.api
    hears(there, here, space_id)
    return more


def test_if_those_who_are_asked_first_are_not_in_a_channel_the_next_ones_are_asked() -> None:
    """At once, and nobody else is left out for the others who do not answer."""
    here, there, space_id, rooms = two_servers()
    general = rooms["general"]
    more = more_servers(here, there, space_id, 5)
    names = [HS2, *more]
    joins(here, f"@bot:{names[4]}", [general])
    bring_back = here.back_up()
    renames(here, OWNER, general)
    more[names[4]].api.copy_rooms(here.api, [general])
    del there.api.rooms[general]
    here = bring_back()
    questions = [name for name, room_id in about_channels(here, space_id) if room_id == general]
    assert questions == names[: 3 * SERVERS_PER_CHANNEL]
    assert last(more[names[4]], general).event_id in here.api.stored_events
    assert behind(here) == []


def test_the_next_time_those_are_asked_first_who_may_know_a_channel() -> None:
    """Not again one that is not in there, and those last who did not answer; whoever sent
    something since then is there again."""
    here, there, space_id, rooms = two_servers()
    general = rooms["general"]
    more = more_servers(here, there, space_id, 4)
    not_in_there, *late = more
    for name in late:
        joins(here, f"@bot:{name}", [general])
    bring_back = here.back_up()
    renames(here, OWNER, general)
    failing = here.api._hs.others.failing
    failing |= {(name, "make_join", general): BUSY for name in (HS2, *late)}
    here = bring_back(horizon_ms=2_000)

    def who_is_asked(wait_ms: int) -> list[str]:
        questions = questions_after(here, wait_ms, space_id)
        assert {room_id for _, room_id in questions} <= {general}
        return [name for name, _ in questions]

    def says_something(name: str) -> None:
        here.api.sent(renames(more[name], f"@bot:{name}", space_id))

    first = [name for name, room_id in about_channels(here, space_id) if room_id == general]
    assert first == [HS2, not_in_there]
    says_something(late[2])
    assert who_is_asked(RETRY_MIN_MS) == [late[2], late[0]]
    assert who_is_asked(RETRY_MIN_MS) == [late[1], late[2]]
    assert who_is_asked(2 * RETRY_MIN_MS) == [HS2, late[0]]
    # One that has nothing to say about it sends something, and then one that has.
    says_something(not_in_there)
    assert who_is_asked(2 * RETRY_MIN_MS) == []
    more[late[2]].api.copy_rooms(here.api, [general])
    failing.clear()
    says_something(late[2])
    assert about_channels(here, space_id)[0] == (late[2], general)
    here.settle()
    assert behind(here) == []


def without_a_room(server: Server, space_id: str) -> set[str]:
    """The rooms of channels that the space names and this server does not have."""
    return {*channels(server, space_id).values()} - server.api.rooms.keys()


def time_until(server: Server, happened: Callable[[], bool], most_ms: int) -> int:
    """How long that takes, about."""
    start = server.api.clock.now_ms
    while not happened():
        server.api.advance(500)
        assert server.api.clock.now_ms < start + most_ms
    return server.api.clock.now_ms - start


@pytest.mark.parametrize("failure", [BUSY, BROKEN])
def test_a_channel_created_since_the_backup_is_waited_for(failure: Exception) -> None:
    """The other servers would delete theirs if the space named another room."""
    here, there, space_id, rooms = two_servers()
    bring_back = here.back_up()
    created = one_more(here, space_id)
    joins(here, RITA, [created])
    there.api.copy_rooms(here.api, [created])
    hears(there, here, space_id, *rooms.values())
    failing = here.api._hs.others.failing
    failing[HS2, "make_join", created] = failure
    here = bring_back(horizon_ms=0)
    assert behind(here) == [space_id] and not here.community.recovery.behind(space_id)
    number = len(here.api.rooms)
    cat = member_join(here, space_id, "cat")
    waits = []
    for _ in range(5):
        here.api._hs.others.asked.clear()
        waits.append(time_until(here, lambda: (HS2, created) in asked(here), 60_000))
        # Everything else goes on, and does not make it ask any sooner.
        resolve(here.community.reconciler.run_full(space_id))
        assert without_a_room(here, space_id) == {created}
        assert len(here.api.rooms) == number and behind(here) == [space_id]
    assert waits == pytest.approx([LOST_MIN_MS * 2**n for n in range(5)], abs=1_000)
    assert memberships(here, cat, rooms.values()) == {"join"}
    # It waits for it after a restart as well.
    here = here.restart()
    assert without_a_room(here, space_id) == {created}
    failing.clear()
    here.settle(horizon_ms=RETRY_MAX_MS)
    assert channels(here, space_id)["late"] == created
    assert here.api.room(created).creator == SERVICE
    assert {here.api.room(created).membership(user) for user in (OWNER, RITA, cat)} == {"join"}
    assert behind(here) == [] and resolve(here.community.store.pending_spaces()) == []


def test_after_an_hour_it_is_created_anew() -> None:
    here, there, space_id, rooms = two_servers()
    bring_back = here.back_up()
    created = one_more(here, space_id)
    hears(there, here, space_id, *rooms.values())
    here.api._hs.others.failing[HS2, "make_join", created] = BUSY
    here = bring_back(horizon_ms=0)
    hour_ms = 3_600_000
    assert time_until(here, lambda: not without_a_room(here, space_id), 2 * hour_ms) > hour_ms
    assert asked(here).count((HS2, created)) == LOST_TRIES + 1
    late = channels(here, space_id)["late"]
    assert late != created and here.api.room(late).membership(OWNER) == "join"
    here.settle(horizon_ms=2 * RETRY_MAX_MS)
    assert asked(here).count((HS2, created)) == LOST_TRIES + 1
    assert behind(here) == [] and resolve(here.community.store.pending_spaces()) == []


@pytest.mark.parametrize("in_the_backup", [True, False])
def test_nobody_is_asked_about_a_channel_any_more_that_the_owner_took_away(
    in_the_backup: bool,
) -> None:
    here, there, space_id, rooms = two_servers()
    before = here.api.room(space_id).content(ev.CHANNELS)
    if in_the_backup:
        created = one_more(here, space_id)
    bring_back = here.back_up()
    if not in_the_backup:
        created = one_more(here, space_id)
    hears(there, here, space_id, *rooms.values())
    here.api._hs.others.failing[HS2, "make_join", created] = BUSY
    here = bring_back(horizon_ms=0)
    assert channels(here, space_id)["late"] == created
    write(here, OWNER, space_id, ev.CHANNELS, before)
    here.settle()
    assert channels(here, space_id) == rooms
    # Until then it is still here if it was in the backup.
    assert delete_ended(here, 10 * MINUTE) == ([created] if in_the_backup else [])
    questions = asked(here).count((HS2, created))
    here.settle(horizon_ms=2 * RETRY_MAX_MS)
    assert asked(here).count((HS2, created)) == questions
    assert behind(here) == [] and resolve(here.community.store.pending_spaces()) == []


# -- who waits ----------------------------------------------------------------


def not_yet_back(server: Server, bring_back: Any) -> Server:
    """That server goes back to its backup while it reaches nobody. By now it does again, and
    has not asked anybody yet."""
    others = server.api._hs.others
    up = dict(others.up)
    others.up.clear()
    server = bring_back(horizon_ms=2_000)
    server.api._hs.others.up |= up
    server.api._hs.others.left_alone.clear()
    server.api.clock.advance(RETRY_MIN_MS)
    server.api._hs.others.asked.clear()
    return server


@pytest.mark.parametrize("refused", [False, True])
def test_a_pass_that_waited_long_for_the_others_comes_again(refused: bool) -> None:
    here, there, space_id, rooms = two_servers()
    everywhere = [space_id, *rooms.values()]
    cat = member_join(here, space_id, "cat")
    here.settle()
    bring_back = here.back_up()
    joins(here, SAM, everywhere)
    hears(there, here, *everywhere)
    here = not_yet_back(here, bring_back)
    # Something for the pass to do.
    del here.api.room(rooms["files"]).state["m.room.member", cat]
    events = here.api._hs.federation_events
    events.held_up = held_up = defer.Deferred()
    message = started(here.api.receive(there.api.message(RITA, rooms["files"])))
    calls = list(here.api.membership_calls)
    waiting = started(here.community.reconciler.run_full(space_id))
    here.api._hs.reactor.advance(PASS_S - 1)
    assert not waiting.called
    here.api._hs.reactor.advance(1)
    assert waiting.called and here.api.membership_calls == calls
    if refused:
        events.refused = {e.event_id for r in everywhere for e in there.api.room(r).timeline}
    events.held_up = None
    held_up.callback(None)
    here.settle()
    assert message.called or refused
    assert memberships(here, SAM, everywhere) == ({None} if refused else {"join"})
    assert memberships(here, cat, everywhere) == {"join"}
    assert behind(here) == []


def test_a_pass_that_waited_in_vain_comes_again() -> None:
    here, there, space_id, rooms = two_servers()
    cat = member_join(here, space_id, "cat")
    here.settle()
    here = not_yet_back(here, here.back_up())
    del here.api.room(rooms["files"]).state["m.room.member", cat]
    others = here.api._hs.others
    others.silent.add("make_join")
    here.api.sent(there.api.message(RITA, rooms["files"]))
    waiting = started(here.community.reconciler.run_full(space_id))
    here.api._hs.reactor.advance(PASS_S)
    assert waiting.called
    others.up.clear()
    others.answer_now()
    here.settle(horizon_ms=RETRY_MIN_MS)
    assert behind(here) == [space_id]
    assert here.api.room(rooms["files"]).membership(cat) == "join"


def test_that_a_closing_was_taken_back_is_known_once_another_server_answered() -> None:
    """WP10 asks for that before it goes on with a closing that is in the backup."""
    here, there, space_id, rooms = two_servers()
    hooks = here.module.ctx.hooks
    resolve(hooks.recover_community(space_id))  # nothing is missing
    resolve(hooks.freeze_community(space_id, here.api.clock.now_ms + 7 * ev.DAY_MS))
    here.settle()
    hears(there, here, space_id)
    bring_back = here.back_up()
    resolve(hooks.unfreeze_community(space_id))
    here.settle()
    hears(there, here, space_id)
    here = not_yet_back(here, bring_back)
    hooks, others, space = here.module.ctx.hooks, here.api._hs.others, here.api.room(space_id)
    resolve(hooks.recover_community(space_id))  # nobody has answered so far
    assert space.content(ev.FROZEN)["frozen"] is True

    others.silent.add("make_join")
    here.api.sent(there.api.message(RITA, rooms["general"]))
    waiting = started(hooks.recover_community(space_id))
    here.api._hs.reactor.advance(PASS_S)
    with pytest.raises(TimeoutError):
        waiting.result.raiseException()
    waiting.addErrback(lambda _: None)
    waiting = started(hooks.recover_community(space_id))
    assert not waiting.called and space.content(ev.FROZEN)["frozen"] is True
    others.answer_now()
    assert waiting.called and space.content(ev.FROZEN)["frozen"] is False


def test_what_is_sent_to_the_space_waits_for_what_is_missing_and_a_message_does_not() -> None:
    here, there, space_id, rooms = two_servers()
    bring_back = here.back_up()
    renames(here, OWNER, space_id)
    hears(there, here, space_id)
    here = not_yet_back(here, bring_back)
    others = here.api._hs.others
    others.silent.add("backfill")
    message = started(here.api.receive(there.api.message(RITA, rooms["general"])))
    change = started(here.api.receive(renames(there, RITA, space_id)))
    assert message.called and not change.called
    others.answer_now()
    assert change.called
    assert same(here, there, space_id)
    assert gaps(here) == []


def test_it_waits_until_its_server_was_asked() -> None:
    """While others are being asked, that is the next time."""
    here, there, space_id, _ = two_servers()
    joins(here, TOM, [space_id])
    hears(there, here, space_id)
    bring_back = here.back_up()
    renames(here, OWNER, space_id)
    hears(there, here, space_id)
    here = not_yet_back(here, bring_back)
    others = here.api._hs.others
    up = dict(others.up)
    others.up.clear()
    others.silent.add("make_join")
    third = start_server(HS3)
    third.api.copy_rooms(here.api, [space_id])
    first = started(here.api.receive(renames(third, TOM, space_id)))
    change = started(here.api.receive(renames(there, RITA, space_id)))
    others.answer_now()
    assert first.called and not change.called
    others.up |= up
    here.api.advance(RETRY_MIN_MS)
    assert change.called and gaps(here) == []


def test_if_its_server_does_not_tell_what_is_missing_the_state_that_it_gives_counts() -> None:
    """The backup is from when somebody else was the owner."""
    here, there, space_id, _ = two_servers()
    paul = member_join(here, space_id, "paul")
    here.settle()
    bring_back = here.back_up()
    write(here, OWNER, space_id, ev.SETTINGS, settings(here, space_id, owner=paul))
    here.settle()
    write(here, paul, space_id, ev.ROLES, {"v": 1, "admins": [OWNER]})
    here.settle()
    days = settings(here, space_id)["retention_days"] - 1
    write(here, paul, space_id, ev.SETTINGS, settings(here, space_id, retention_days=days))
    here.settle()
    for number in range(12):
        renames(here, paul, space_id, f"第 {number} 个名字")
    hears(there, here, space_id)
    here = not_yet_back(here, bring_back)
    here.api._hs.others.silent.add("backfill")
    change = started(here.api.receive(renames(there, RITA, space_id)))
    assert not change.called
    here.api._hs.reactor.advance(ANSWER_S)
    assert change.called and gaps(here) == [ten_before(there, space_id)]
    here.settle(horizon_ms=2_000)
    assert behind(here) == [space_id]
    space = here.api.room(space_id)
    assert space.content(ev.SETTINGS)["owner"] == paul
    assert space.content(ev.SETTINGS)["retention_days"] == days
    assert space.content(ev.ROLES)["admins"] == [OWNER]
    assert (space.level(paul), space.level(OWNER)) == (90, 50)
    assert space.content(ev.STATUS)["rejected"] == []


def test_an_event_comes_in_though_it_cannot_be_told_what_is_missing(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    here, there, space_id, _ = two_servers()
    here = not_yet_back(here, here.back_up())
    monkeypatch.setattr(here.community.recovery, "_ask", None)
    event = renames(there, RITA, space_id)
    here.api.sent(event)
    assert last(here, space_id).event_id == event.event_id


def test_nobody_waits_forever() -> None:
    here, there, space_id, _ = two_servers()
    bring_back = here.back_up()
    renames(here, OWNER, space_id)
    hears(there, here, space_id)
    here = not_yet_back(here, bring_back)
    here.api._hs.federation_events.held_up = defer.Deferred()
    event = renames(there, RITA, space_id)
    waiting = started(here.community.recovery.check_event_for_spam(event))
    here.api._hs.reactor.advance(SENDER_S - 1)
    assert not waiting.called
    here.api._hs.reactor.advance(1)
    assert waiting.called


def test_what_somebody_wrote_without_the_power_does_not_count_after_a_restore() -> None:
    """rita was an admin at the time of the backup and is not any more. What her server sends
    is the first thing that the community's server hears of."""
    here, there, space_id, _ = two_servers()
    uma = member_join(here, space_id, "uma")
    write(here, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [RITA]})
    joins(here, TOM, [space_id])
    hears(there, here, space_id)
    bring_back = here.back_up()
    write(here, OWNER, space_id, ev.ROLES, {"v": 1, "admins": []})
    here.settle()
    until = {"v": 1, "until_ts": here.api.clock.now_ms + 3_600_000}
    mute = resolve(  # her server has not heard of that yet
        there.api.create_and_send_event_into_room(
            {
                "type": ev.MUTE,
                "state_key": ev.mute_state_key(uma),
                "room_id": space_id,
                "sender": RITA,
                "content": until,
            }
        )
    )
    third = start_server(HS3)
    third.api.copy_rooms(here.api, [space_id])
    here.api._hs.others.up = {HS3: third.api}
    here = not_yet_back(here, bring_back)
    here.api.sent(mute)
    here.settle()
    assert here.api.room(space_id).content(ev.ROLES)["admins"] == []
    assert (ev.MUTE, ev.mute_state_key(uma)) not in here.api.room(space_id).state


def test_nobody_is_let_in_any_more_who_was_removed_since_the_backup() -> None:
    """Whoever is to come into a channel waits for their turn."""
    here, there, space_id, rooms = two_servers()
    cat = member_join(here, space_id, "cat")
    here.settle()
    hears(there, here, space_id)
    bring_back = here.back_up()
    resolve(here.api.update_room_membership(cat, cat, space_id, "leave"))
    here.settle()
    hears(there, here, space_id)
    here = not_yet_back(here, bring_back)
    files = rooms["files"]
    del here.api.room(files).state["m.room.member", cat]
    arrival = _Action(files, cat, plan.Op.JOIN, "$cause", {})
    here.community.reconciler._communities[space_id].arrivals[files] = {cat: arrival}
    calls = here.api.membership_calls
    here.api.sent(renames(there, RITA, space_id))
    here.settle()
    assert here.api.room(space_id).membership(cat) == "leave"
    assert (cat, cat, files, "join") not in calls


# -- who is asked -------------------------------------------------------------


def test_who_came_since_the_backup_may_have_brought_another_server_along() -> None:
    here, there, space_id, rooms = two_servers()
    everywhere = [space_id, *rooms.values()]
    for room_id in rooms.values():
        here.api.remote(RITA, RITA, room_id, "leave")
    here.settle()
    bring_back = here.back_up()
    joins(here, TOM, everywhere)
    third = start_server(HS3)
    third.api.copy_rooms(here.api, everywhere)
    here.api._hs.others.up[HS3] = third.api
    hears(there, here, space_id)
    here = bring_back()
    assert memberships(here, TOM, everywhere) == {"join"}
    assert TOM not in {target for _, target, _, _ in here.api.membership_calls}


def test_a_few_of_many_servers_are_asked_those_first_that_are_there_the_longest() -> None:
    here, _, space_id, rooms = two_servers()
    names = [f"more{number}.usir.test" for number in reversed(range(30))]
    for name in names:
        joins(here, f"@bot:{name}", [space_id, *rooms.values()])
    others = here.api._hs.others
    others.up |= dict.fromkeys(names, here.api)
    bring_back = here.back_up()
    here = bring_back()
    first = [HS2, *names]
    assert [name for name, room in asked(here) if room == space_id] == first[:MAX_SERVERS]
    channel = [name for name, room in asked(here) if room == rooms["general"]]
    assert channel == first[:SERVERS_PER_CHANNEL]
    # If none of these answers, the next ones are asked, but not all.
    for name in first[: 2 * MAX_SERVERS]:
        del others.up[name]
    here = bring_back()
    assert [name for name, room in asked(here) if room == space_id] == first[: 3 * MAX_SERVERS]
    channel = [name for name, room in asked(here) if room == rooms["general"]]
    assert channel == first[2 * MAX_SERVERS :][:SERVERS_PER_CHANNEL]
    assert behind(here) == []
    others.up.clear()
    here = bring_back(horizon_ms=2_000)
    assert len(asked(here)) == MOST_ASKED and behind(here) == [space_id]


def test_once_the_space_is_back_nothing_waits_for_its_channels() -> None:
    """Nor for the servers that nobody asked, because another one had told."""
    here, there, space_id, rooms = two_servers()
    more = more_servers(here, there, space_id, 2 * MAX_SERVERS)
    bring_back = here.back_up()
    joins(here, SAM, [space_id])
    hears(there, here, space_id)
    busy = {(name, "make_join", rooms["files"]): BUSY for name in (HS2, *more)}
    here.api._hs.others.failing |= busy
    here = bring_back(horizon_ms=2_000)
    recovery = here.community.recovery
    assert here.api.room(space_id).membership(SAM) == "join"
    assert recovery.unfinished(space_id) and not recovery.behind(space_id)
    renames(there, RITA, space_id)
    here.api.sent(renames(there, RITA, space_id, "再一个新名字"))


@pytest.mark.parametrize("in_the_backup", [True, False])
def test_not_everybody_is_asked_about_a_channel_that_nobody_knows(in_the_backup: bool) -> None:
    here, there, space_id, _ = two_servers()
    more = more_servers(here, there, space_id, MOST_ASKED + 5)
    if in_the_backup:
        created = one_more(here, space_id)
    bring_back = here.back_up()
    if not in_the_backup:
        created = one_more(here, space_id)
    hears(there, here, space_id)
    here = bring_back()
    assert [name for name, room_id in asked(here) if room_id == created] == [
        *[HS2, *more][:MOST_ASKED]
    ]
    assert (channels(here, space_id)["late"] == created) is in_the_backup
    assert behind(here) == []


def test_who_is_not_in_the_community_has_no_say() -> None:
    """Any server can send something, and answer that there is nothing new."""
    here, there, space_id, rooms = two_servers()
    everywhere = [space_id, *rooms.values()]
    bring_back = here.back_up()
    joins(here, SAM, everywhere)
    hears(there, here, *everywhere)
    here = not_yet_back(here, bring_back)
    others = here.api._hs.others
    others.up.clear()
    third = start_server(HS3)
    third.api.copy_rooms(here.api, [space_id])
    third.api.join_copy(TOM, space_id)
    others.up[HS3] = third.api
    others.latest = [last(here, space_id).event_id]
    message = third.api.message(TOM, space_id)
    resolve(here.community.recovery.check_event_for_spam(message))
    assert (HS3, space_id) in asked(here) and behind(here) == [space_id]
    others.latest = None
    others.up = {HS2: there.api}
    others.left_alone.clear()
    here.settle()
    assert memberships(here, SAM, everywhere) == {"join"}


def test_whoever_sent_something_last_is_asked_first() -> None:
    here, _, space_id, _ = two_servers()
    for number in range(9):
        joins(here, f"@bot:more{number}.usir.test", [space_id])
    joins(here, TOM, [space_id])
    third = start_server(HS3)
    third.api.login("tom")
    third.api.copy_rooms(here.api, [space_id])
    here = not_yet_back(here, here.back_up())
    here.api._hs.others.up = {HS3: third.api}
    here.api.sent(renames(third, TOM, space_id))
    assert asked(here)[0] == (HS3, space_id)
    assert len([name for name, room in asked(here) if room == space_id]) == MAX_SERVERS


def test_blocked_servers_are_not_asked() -> None:
    """Nor if something of theirs was still under way."""
    here, there, space_id, rooms = two_servers()
    joins(here, TOM, [space_id])
    here.api._hs.others.up[HS3] = start_server(HS3).api
    here = not_yet_back(here, here.back_up())
    policy = FakePolicy()
    policy.blocked_servers.add(HS2)
    here.module.ctx.policy.install(policy, owner="test")
    here.api.sent(there.api.message(RITA, rooms["general"]))
    assert {name for name, _ in asked(here)} == {HS3}


def test_communities_come_back_a_few_at_a_time() -> None:
    """What comes is in memory until all of a room is there."""
    here, _, space_id, _ = two_servers()
    spaces = [space_id]
    for number in range(COMMUNITY_CONCURRENCY + 1):
        other = here.create_community(f"owner{number}")
        here.settle()
        joins(here, RITA, [other])
        spaces.append(other)
    here = not_yet_back(here, here.back_up())
    others = here.api._hs.others
    others.silent.add("make_join")
    for space in spaces:
        event = here.api.message(RITA, space)
        started(here.community.recovery.check_event_for_spam(event))
    assert len(asked(here)) == COMMUNITY_CONCURRENCY
    others.answer_now()
    here.api._hs.reactor.advance(0)
    assert {room for _, room in asked(here)} >= set(spaces)
