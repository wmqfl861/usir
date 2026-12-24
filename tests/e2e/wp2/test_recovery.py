# SPDX-License-Identifier: AGPL-3.0-only
"""hs1 goes back to a backup and gets what happened since in its communities from hs2, before
its reconciler goes by what it has (``usir_synapse.community.recovery``; verification report
04, finding 22). It was down for a while, and what happened meanwhile counts. Closer:
tests/community/test_recovery.py."""

from __future__ import annotations

from typing import Any

from harness import (
    CHANNELS,
    MEMBER,
    MUTE,
    Homeserver,
    RequestFailed,
    User,
    back_up,
    bring_back,
    compose,
    now_ms,
    start,
    wait_for,
    wait_healthy,
)
from test_federation import SETTLE_S, appoint, community, level
from test_late_events import (
    acts,
    changes,
    comes_in,
    decided,
    events,
    everywhere,
    hands_on,
    is_called,
    names,
    quiet,
    says,
)
from test_missed_removals import completed, heard


def talk(rooms: list[str], *users: User) -> None:
    """Everybody reads what the others write."""
    for writer in users:
        for room_id in rooms:
            status, body = writer.send_text(room_id, "还在吗")
            assert status == 200, body
            sent = body["event_id"]
            for reader in users:
                wait_for("it to arrive", lambda u=reader, r=room_id, e=sent: heard(u, r, e))


def comes_back(viewer: User, rooms: list[str], before: Any, *others: User) -> None:
    """Wait until the rooms are what they were, on the viewer's server."""

    def different() -> list[Any]:
        now = decided(everywhere(viewer, rooms), *others)
        return [
            (room_id, key, said.get(key), now[room_id].get(key))
            for room_id, said in before.items()
            for key in {*said, *now[room_id]}
            if said.get(key) != now[room_id].get(key)
        ]

    def same() -> bool:
        try:
            return not different()
        except RequestFailed:  # the server does not know yet that the viewer is in there
            return False

    try:
        wait_for("everything to be as it was", same, SETTLE_S)
    except AssertionError:
        assert different() == []
        raise


def test_what_happened_since_the_backup_comes_back(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    ann, space_id, channels = community(hs1, stamp)
    rooms = [space_id, *channels.values()]
    paul, uma, vic, nell = (hs1.login(f"{name}{stamp}") for name in ("paul", "uma", "vic", "nell"))
    rita, tom, sam = (hs2.login(f"{name}{stamp}") for name in ("rita", "tom", "sam"))
    for user in (paul, uma, vic):
        assert user.join(space_id)[0] == 200
    for user in (rita, tom):
        comes_in(user, hs1, *rooms)
    appoint(ann, space_id, tom)
    completed(hs2, rooms)
    quiet(ann, rooms)
    back_up(hs1)

    # Somebody comes from each server, tom is dismissed, and rita is an admin for a while.
    comes_in(sam, hs1, *rooms)
    assert nell.join(space_id)[0] == 200
    appoint(ann, space_id, rita)
    wait_for("rita's power on hs2", lambda: level(rita, space_id, rita.user_id) == 50, SETTLE_S)
    says(rita, space_id, MUTE, {"v": 1, "until_ts": now_ms() + 3_600_000}, uma.state_key)
    acts(rita, space_id, "ban", vic)
    wait_for("vic to be banned", lambda: ann.membership(space_id, vic.user_id) == "ban")
    appoint(ann, space_id)
    # The community has a new owner, who adds a channel and changes how people come in.
    hands_on(ann, space_id, rooms, paul)
    listed = paul.content(space_id, CHANNELS)
    one_more = {"key": "late", "name": "后来的", "kind": "chat", "order": 9}
    says(paul, space_id, CHANNELS, {**listed, "channels": [*listed["channels"], one_more]})
    changes(paul, space_id, join_mode="approval")
    channels = paul.channels(space_id, count=4)
    rooms, general, late = [space_id, *channels.values()], channels["general"], channels["late"]
    for user in (rita, tom, sam):
        wait_for("them in it", lambda u=user: u.join(late, hs1.name)[0] == 200, SETTLE_S)
    said = [paul.send_text(general, f"第 {n} 句")[1]["event_id"] for n in range(15)]
    before = decided(quiet(paul, rooms))
    comes_back(sam, rooms, before)
    wait_for("hs2 to have the messages", lambda: heard(sam, general, said[-1]))

    bring_back(hs1)
    comes_back(paul, rooms, before)
    assert decided(quiet(paul, rooms)) == before
    # Nobody was taken out and let in again.
    assert decided(everywhere(sam, rooms)) == before
    assert heard(paul, general, said[0])
    talk([general, late], paul, sam)
    assert decided(quiet(paul, rooms)) == before


def test_what_is_done_here_before_anybody_answers_counts_as_well(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    """hs2 is down while hs1 comes back. People here go on from the time of the backup: bob is
    still an admin, vic is a member, and anybody can come in."""
    ann, space_id, channels = community(hs1, stamp)
    rooms, general = [space_id, *channels.values()], channels["general"]
    bob, vic, uma, kim = (hs1.login(f"{name}{stamp}") for name in ("bob", "vic", "uma", "kim"))
    rita, sam = (hs2.login(f"{name}{stamp}") for name in ("rita", "sam"))
    for user in (bob, vic, uma):
        assert user.join(space_id)[0] == 200
    comes_in(rita, hs1, *rooms)
    appoint(ann, space_id, bob)
    completed(hs2, rooms)
    quiet(ann, rooms)
    back_up(hs1)

    comes_in(sam, hs1, *rooms)
    acts(bob, space_id, "ban", vic)
    says(bob, space_id, MUTE, {"v": 1, "until_ts": now_ms() + 3_600_000}, uma.state_key)
    appoint(ann, space_id)
    changes(ann, space_id, join_mode="approval")
    before = decided(quiet(ann, rooms), ann, kim)
    comes_back(sam, rooms, before, ann, kim)
    compose("stop", hs2.service)
    try:
        bring_back(hs1, alone=True)
        is_called(ann, "回来了")
        assert kim.join(space_id)[0] == 200
        wait_for("kim in every channel", lambda: {*rooms} <= kim.joined_rooms(), SETTLE_S)
        assert ann.membership(space_id, vic.user_id) == "join"
        assert level(ann, space_id, bob.user_id) == 50
    finally:
        compose("start", hs2.service)
        wait_healthy(hs2)

    # hs1 asks as soon as it hears from hs2.
    assert sam.send_text(general, "你们还在吗")[0] == 200
    comes_back(ann, rooms, before, ann, kim)
    now = quiet(ann, rooms)
    assert decided(now, ann, kim) == before
    assert names(ann, rooms, ann) == {"回来了"}
    assert {ann.membership(room_id, kim.user_id) for room_id in rooms} == {"join"}
    assert vic.join(space_id)[0] == 403
    talk([general], ann, sam)
    wait_for("the same on hs2", lambda: events(everywhere(sam, rooms)) == events(now), SETTLE_S)


def test_what_an_admin_elsewhere_changed_while_this_server_was_down_counts(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    """The database of hs1 is as it was. So much happened that Synapse does not get all of it
    from hs2, but the state of the rooms after it."""
    ann, space_id, channels = community(hs1, stamp)
    rooms, general = [space_id, *channels.values()], channels["general"]
    uma, vic, kim = (hs1.login(f"{name}{stamp}") for name in ("uma", "vic", "kim"))
    rita = hs2.login(f"rita{stamp}")
    for user in (uma, vic, kim):
        assert user.join(space_id)[0] == 200
    comes_in(rita, hs1, *rooms)
    appoint(ann, space_id, rita)
    wait_for("rita's power on hs2", lambda: level(rita, space_id, rita.user_id) == 50, SETTLE_S)
    for_an_hour = {"v": 1, "until_ts": now_ms() + 3_600_000}
    says(rita, space_id, MUTE, for_an_hour, uma.state_key)
    wait_for("uma to be silent", lambda: level(ann, general, uma.user_id) == -1, SETTLE_S)
    completed(hs2, rooms)
    quiet(ann, rooms)

    said = []
    compose("stop", hs1.service)
    try:
        says(rita, space_id, MUTE, {}, uma.state_key)
        says(rita, space_id, MUTE, for_an_hour, kim.state_key)
        acts(rita, space_id, "ban", vic)
        for number in range(12):
            name = f"第 {number} 个名字"
            is_called(rita, name)
            # Synapse gives up saying the one before if it has not got to that yet.
            wait_for("the name in the rooms", lambda n=name: names(rita, rooms, rita) == {n})
            said.append(events(everywhere(rita, [space_id]))[space_id][(MEMBER, rita.user_id)])
        # From then on it has only the last event of each room for hs1, as after an hour.
        compose("restart", hs2.service)
        wait_healthy(hs2)
    finally:
        start(hs1)
    wait_for("the news on hs1", lambda: names(ann, rooms, rita) == {"第 11 个名字"}, SETTLE_S)
    now = quiet(ann, rooms)
    assert [heard(ann, space_id, event) for event in (said[0], said[-1])] == [False, True]
    assert ann.content(space_id, MUTE, uma.state_key) == {}
    assert ann.content(space_id, MUTE, kim.state_key) == for_an_hour
    assert [level(ann, general, user.user_id) for user in (uma, kim)] == [None, -1]
    assert {ann.membership(room_id, vic.user_id) for room_id in rooms} == {"ban"}
    wait_for("the same on hs2", lambda: events(everywhere(rita, rooms)) == events(now), SETTLE_S)
