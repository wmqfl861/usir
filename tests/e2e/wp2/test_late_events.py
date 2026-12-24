# SPDX-License-Identifier: AGPL-3.0-only
"""A server that is behind goes on in a community in which much was decided meanwhile.

hs2 is restored from a backup, or was down, and does not know what happened since. What its
users do then follows what it knows, and both servers work out the state of the rooms from the
two sides. What was decided has to stay in effect, on hs2 as well
(``usir_synapse.community.merges``; verification report 04, finding 21). With one server, and
closer: tests/community/test_synapse_merges.py."""

from __future__ import annotations

import time
from collections.abc import Iterable
from typing import Any

from harness import (
    CREATE,
    MEMBER,
    MUTE,
    MUTE_ALL,
    NS,
    PL,
    SETTINGS,
    STATUS,
    Homeserver,
    User,
    back_up,
    bring_back,
    clear_backoff,
    compose,
    now_ms,
    q,
    wait_for,
    wait_healthy,
)
from test_federation import SETTLE_S, appoint, community, level
from test_missed_removals import completed

JOIN_RULES, NAME, RETENTION = "m.room.join_rules", "m.room.name", "m.room.retention"
#: The state of some rooms: by room and key, the event.
Rooms = dict[str, dict[tuple[str, str], dict[str, Any]]]


def everywhere(viewer: User, rooms: Iterable[str]) -> Rooms:
    return {room_id: viewer.state(room_id) for room_id in rooms}


def events(rooms: Rooms) -> dict[str, dict[tuple[str, str], str]]:
    """Only which event it is."""
    return {
        room_id: {key: event["event_id"] for key, event in state.items()}
        for room_id, state in rooms.items()
    }


def quiet(viewer: User, rooms: Iterable[str]) -> Rooms:
    """The state of the rooms once hs1 has done all that follows from what happened."""

    def unchanged() -> Rooms | None:
        before = everywhere(viewer, rooms)
        time.sleep(3)
        after = everywhere(viewer, rooms)
        return after if events(after) == events(before) else None

    return wait_for("the end of it", unchanged, SETTLE_S)


def decided(rooms: Rooms, *others: User) -> dict[str, dict[tuple[str, str], Any]]:
    """The events without those that say who these users are. Of the levels and the join rule,
    what they say: where something was put right, they are said once more, and the service account
    comes in once more. The status may be said again by a pass that was under way."""
    found: dict[str, dict[tuple[str, str], Any]] = {}
    for room_id, state in events(rooms).items():
        said = {
            key: {**rooms[room_id][key]["content"], f"{NS}.cause": None}
            for key in ((PL, ""), (JOIN_RULES, ""), (STATUS, ""))
            if key in state
        }
        found[room_id] = {**state, **said}
        service = rooms[room_id][(CREATE, "")]["sender"]
        for user_id in (service, *(user.user_id for user in others)):
            found[room_id].pop((MEMBER, user_id), None)
    return found


def comes_in(user: User, hs1: Homeserver, space_id: str, *channels: str) -> None:
    """A user of hs2. Only the first one of a server is let into the channels at once: the
    others wait for the invitations, or for hs2 to know that they are in the space."""
    status, body = user.join(space_id, hs1.name)
    assert status == 200, body
    for room_id in channels:
        wait_for(
            "the member in the channel",
            lambda r=room_id: user.join(r, hs1.name)[0] == 200,
            SETTLE_S,
        )


def says(user: User, space_id: str, event_type: str, content: Any, state_key: str = "") -> None:
    status, body = user.put_state(space_id, event_type, state_key, content)
    assert status == 200, body


def acts(user: User, space_id: str, action: str, on: User) -> None:
    status, body = user.act(space_id, action, on.user_id)
    assert status == 200, body


def changes(user: User, space_id: str, **settings: Any) -> None:
    says(user, space_id, SETTINGS, {**user.content(space_id, SETTINGS), **settings})


def hands_on(owner: User, space_id: str, rooms: Iterable[str], to: User) -> None:
    changes(owner, space_id, owner=to.user_id)
    wait_for(
        "the new owner everywhere",
        lambda: all(level(to, room_id, to.user_id) == 90 for room_id in rooms),
        SETTLE_S,
    )


def is_called(user: User, name: str) -> None:
    """The user takes another name. Their server says so in every room they are in."""
    path = f"/_matrix/client/v3/profile/{q(user.user_id)}/displayname"
    user.ok("PUT", path, {"displayname": name})


def names(viewer: User, rooms: Iterable[str], of: User) -> set[str | None]:
    members = (viewer.content(room_id, MEMBER, of.user_id) or {} for room_id in rooms)
    return {member.get("displayname") for member in members}


def test_what_was_decided_stays_when_a_server_that_is_behind_goes_on(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    """Most of it was decided by people who have no say in it any more. On hs2 someone comes
    in, as everybody could, a former admin removes a member, and a name changes."""
    ann, space_id, channels = community(hs1, stamp)
    rooms = [space_id, *channels.values()]
    bob, paul, pest, goes, loud, stays, late = (
        hs1.login(f"{name}{stamp}")
        for name in ("bob", "paul", "pest", "goes", "loud", "stays", "late")
    )
    rita, omar, nora = (hs2.login(f"{name}{stamp}") for name in ("rita", "omar", "nora"))
    for user in (rita, omar):
        comes_in(user, hs1, *rooms)
    for user in (bob, paul, pest, goes, loud, stays):
        assert user.join(space_id)[0] == 200
    appoint(ann, space_id, bob, omar)
    wait_for("hs2 to know the admins", lambda: level(omar, space_id, omar.user_id) == 50)
    # A community in which nobody decides anything.
    _, other_id, others = community(hs1, f"other{stamp}")
    elsewhere = [other_id, *others.values()]
    comes_in(rita, hs1, *elsewhere)
    completed(hs2, [*rooms, *elsewhere])
    quiet(ann, rooms)
    back_up(hs2)

    for came_to in (space_id, other_id):
        assert late.join(came_to)[0] == 200
    acts(bob, space_id, "ban", pest)
    acts(bob, space_id, "kick", goes)
    says(bob, space_id, MUTE, {"v": 1, "until_ts": now_ms() + 3_600_000}, loud.state_key)
    hands_on(ann, space_id, rooms, paul)
    appoint(paul, space_id)
    changes(paul, space_id, join_mode="approval")
    before = decided(quiet(paul, rooms), rita, nora)
    before_elsewhere = quiet(late, elsewhere)
    bring_back(hs2)

    status, body = nora.join(space_id)
    assert status == 200, body
    acts(omar, space_id, "kick", stays)
    is_called(rita, "又连上了")

    wait_for("the news on hs1", lambda: names(paul, rooms, rita) == {"又连上了"}, SETTLE_S)
    now = quiet(paul, rooms)
    assert decided(now, rita, nora) == before
    assert paul.membership(space_id, nora.user_id) != "join"
    # hs2 has that from the event which put it right. In a channel it hears of what it
    # missed when somebody says something there.
    in_space = events({space_id: now[space_id]})
    wait_for("the space on hs2", lambda: events(everywhere(rita, [space_id])) == in_space, SETTLE_S)
    assert space_id not in nora.joined_rooms()
    for room_id in channels.values():
        assert paul.send_text(room_id, "都在")[0] == 200
    wait_for("the channels on hs2", lambda: events(everywhere(rita, rooms)) == events(now))
    # Where nothing was taken back, hs1 has nothing to say.
    after = events(quiet(late, elsewhere))
    assert names(late, elsewhere, rita) == {"又连上了"}
    for room_id, state in events(before_elsewhere).items():
        assert {**after[room_id], (MEMBER, rita.user_id): state[(MEMBER, rita.user_id)]} == state


def test_who_has_no_say_any_more_changes_nothing_while_the_owner_goes_on(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    """On hs2 a former admin has everybody be silent, a member who was banned takes another
    name, and more happens in a row. The owner decides something in between."""
    ann, space_id, channels = community(hs1, stamp)
    rooms = [space_id, *channels.values()]
    paul, pest = (hs1.login(f"{name}{stamp}") for name in ("paul", "pest"))
    rita, omar, gil, nora = (
        hs2.login(f"{name}{stamp}") for name in ("rita", "omar", "gil", "nora")
    )
    for user in (rita, omar, gil):
        comes_in(user, hs1, *rooms)
    for user in (paul, pest):
        assert user.join(space_id)[0] == 200
    appoint(ann, space_id, omar)
    wait_for("hs2 to know the admin", lambda: level(omar, space_id, omar.user_id) == 50)
    completed(hs2, rooms)
    quiet(ann, rooms)
    back_up(hs2)

    acts(omar, space_id, "ban", gil)
    wait_for("the ban on hs1", lambda: ann.membership(space_id, gil.user_id) == "ban")
    appoint(ann, space_id)
    hands_on(ann, space_id, rooms, paul)
    settings = {**paul.content(space_id, SETTINGS), "retention_days": 30}
    before = decided(quiet(paul, rooms), rita, nora, pest)
    bring_back(hs2)

    says(omar, space_id, MUTE_ALL, {"v": 1, "enabled": True})
    is_called(gil, "还想进来")
    comes_in(nora, hs1, space_id)
    for name in ("一", "二", "三"):
        is_called(rita, name)
        acts(paul, space_id, "unban" if name == "二" else "ban", pest)
    says(paul, space_id, NAME, {"name": "改过的名字"})
    # For the moment that it takes hs1 to put things right, he is not the owner.
    wait_for(
        "the owner's change",
        lambda: paul.put_state(space_id, SETTINGS, "", settings)[0] == 200,
    )

    wait_for("the news on hs1", lambda: names(paul, rooms, rita) == {"三"}, SETTLE_S)
    now = decided(quiet(paul, rooms), rita, nora, pest)
    # All but what the owner has just changed, and what follows from that.
    for state in (now, before):
        for event_type in (SETTINGS, NAME, STATUS):
            state[space_id].pop((event_type, ""))
        for room_id in channels.values():
            state[room_id].pop((RETENTION, ""), None)
    assert now == before
    assert paul.content(space_id, SETTINGS) == settings
    assert paul.content(space_id, NAME) == {"name": "改过的名字"}
    for room_id in rooms:
        assert paul.membership(room_id, pest.user_id) == "ban"
    # As anybody can, she came in while her server was behind.
    assert paul.membership(space_id, nora.user_id) == "join"
    comes_in(nora, hs1, *rooms)
    for room_id in channels.values():
        assert paul.send_text(room_id, "都在")[0] == 200
    after = events(quiet(paul, rooms))
    wait_for("the same on hs2", lambda: events(everywhere(rita, rooms)) == after, SETTLE_S)


def test_a_server_that_was_down_takes_nothing_back(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    """Its user does something before hs1 tries again to send what happened since. That is more
    than hs2 then asks for."""
    ann, space_id, channels = community(hs1, stamp)
    rooms = [space_id, *channels.values()]
    bob, pest, loud = (hs1.login(f"{name}{stamp}") for name in ("bob", "pest", "loud"))
    rita = hs2.login(f"rita{stamp}")
    comes_in(rita, hs1, *rooms)
    for user in (bob, pest, loud):
        assert user.join(space_id)[0] == 200
    completed(hs2, rooms)
    quiet(ann, rooms)
    compose("stop", hs2.service)
    try:
        appoint(ann, space_id, bob)
        wait_for("bob's power", lambda: level(ann, space_id, bob.user_id) == 50)
        acts(bob, space_id, "ban", pest)
        says(bob, space_id, MUTE, {"v": 1, "until_ts": now_ms() + 3_600_000}, loud.state_key)
        for number in range(12):
            assert hs1.login(f"c{number}x{stamp}").join(space_id)[0] == 200
        appoint(ann, space_id)
        changes(ann, space_id, join_mode="approval")
        before = decided(quiet(ann, rooms), rita)
    finally:
        compose("start", hs2.service)
        wait_healthy(hs2)

    assert rita.membership(space_id, pest.user_id) == "join"
    is_called(rita, "又连上了")
    clear_backoff(hs2)
    wait_for("the news on hs1", lambda: names(ann, rooms, rita) == {"又连上了"}, SETTLE_S)
    now = quiet(ann, rooms)
    assert decided(now, rita) == before
    for room_id in channels.values():
        assert ann.send_text(room_id, "都在")[0] == 200
    after = events(now)
    wait_for("the same on hs2", lambda: events(everywhere(rita, rooms)) == after, SETTLE_S)
