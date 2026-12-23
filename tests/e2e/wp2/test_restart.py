# SPDX-License-Identifier: AGPL-3.0-only
"""A reconciler pass killed half-way is completed after the restart (WP2 criterion 2).

A community with 30 channels gets a change that touches every channel: a member
banned (30 bans), or everyone muted (30 power-level events). hs1 is killed with
SIGKILL while the reconciler is applying it, and the database shows how far it got.
After the restart nothing new happens in the community, so only the start-up pass
can finish the job. A kill that came too early or too late is undone and tried
again with another delay, until one lands half-way.

The last test kills hs1 while it creates communities.
"""

from __future__ import annotations

import json
import time
from collections.abc import Callable, Iterable
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass

import pytest

from harness import CHANNELS, MUTE_ALL, SETTINGS, Homeserver, User, kill, sql, start, wait_for

CHANNEL_COUNT = 30
ATTEMPTS = 8
# The reconciler waits 500 ms for more changes before a pass.
FIRST_DELAY_S = 0.7
SETTLE_S = 60
#: When the kill comes after a request to create a community, which takes about a second.
CREATION_DELAYS_S = (0.0, 0.1, 0.2, 0.3, 0.6)


def thirty_channels(owner: User, space_id: str) -> dict[str, str]:
    listing = owner.content(space_id, CHANNELS)
    extra = [
        {"key": f"c{i:02d}", "name": f"频道{i:02d}", "kind": "chat", "order": 3 + i}
        for i in range(CHANNEL_COUNT - len(listing["channels"]))
    ]
    status, body = owner.put_state(
        space_id, CHANNELS, "", {**listing, "channels": [*listing["channels"], *extra]}
    )
    assert status == 200, body
    return owner.channels(space_id, count=CHANNEL_COUNT, timeout_s=SETTLE_S)


def in_list(rooms: Iterable[str]) -> str:
    return ", ".join(f"'{r}'" for r in rooms)


def banned(server: Homeserver, rooms: Iterable[str], user_id: str) -> int:
    return int(
        sql(
            server,
            "SELECT count(*) FROM current_state_events WHERE type = 'm.room.member'"
            f" AND state_key = '{user_id}' AND membership = 'ban'"
            f" AND room_id IN ({in_list(rooms)})",
        )
    )


def muted(server: Homeserver, rooms: Iterable[str]) -> int:
    rows = sql(
        server,
        "SELECT j.json FROM current_state_events c JOIN event_json j USING (event_id)"
        f" WHERE c.type = 'm.room.power_levels' AND c.room_id IN ({in_list(rooms)})",
    ).splitlines()
    return sum(1 for row in rows if json.loads(row)["content"].get("events_default", 0) >= 50)


@dataclass
class Change:
    name: str
    apply: Callable[[], None]
    undo: Callable[[], None]
    #: How many channels show the change, read from the database.
    done: Callable[[], int]
    #: How many channels it changes.
    total: int


def kill_half_way(server: Homeserver, change: Change) -> tuple[int, float]:
    """Apply, kill, restart until a kill lands half-way.

    Returns the channels done at the kill and the seconds from the restarted server
    answering again to all channels done."""
    delay = FIRST_DELAY_S
    for _ in range(ATTEMPTS):
        change.apply()
        time.sleep(delay)
        kill(server)
        at_kill = change.done()
        start(server)
        answering = time.monotonic()
        wait_for(
            f"{change.name} in every channel after the restart",
            lambda: change.done() == change.total,
            SETTLE_S,
        )
        seconds = time.monotonic() - answering
        if 0 < at_kill < change.total:
            return at_kill, seconds
        change.undo()
        wait_for(f"{change.name} undone", lambda: change.done() == 0, SETTLE_S)
        delay = delay * 1.5 if at_kill == 0 else delay / 2
    pytest.fail(f"no kill landed half-way through {change.name} in {ATTEMPTS} attempts")


def report(change: Change, at_kill: int, seconds: float, server: Homeserver) -> None:
    communities = sql(
        server, "SELECT count(*) FROM usir_community_spaces WHERE state <> 'dissolved'"
    )
    print(
        f"\nMEASURE restart {change.name}: {at_kill}/{change.total} done at the kill,"
        f" all {change.total} {seconds:.1f} s after the server answered again"
        f" ({communities} communities on {server.name})"
    )


def test_a_ban_killed_half_way_is_completed_after_the_restart(hs1: Homeserver, stamp: str) -> None:
    owner = hs1.login(f"owner{stamp}")
    space_id = owner.create_community()
    rooms = list(thirty_channels(owner, space_id).values())
    member = hs1.login(f"member{stamp}")
    assert member.join(space_id)[0] == 200
    wait_for("the member in 30 channels", lambda: set(rooms) <= member.joined_rooms(), SETTLE_S)

    def act(action: str) -> None:
        status, body = owner.act(space_id, action, member.user_id)
        assert status == 200, body

    change = Change(
        "ban",
        apply=lambda: act("ban"),
        undo=lambda: act("unban"),
        done=lambda: banned(hs1, rooms, member.user_id),
        total=len(rooms),
    )
    at_kill, seconds = kill_half_way(hs1, change)
    report(change, at_kill, seconds, hs1)
    assert not set(rooms) & member.joined_rooms()


def test_muting_everyone_killed_half_way_is_completed_after_the_restart(
    hs1: Homeserver, stamp: str
) -> None:
    owner = hs1.login(f"owner{stamp}")
    space_id = owner.create_community()
    rooms = [
        room_id
        for key, room_id in thirty_channels(owner, space_id).items()
        if key not in ("announcements", "files")  # only admins post there anyway
    ]

    def mute_all(enabled: bool) -> None:
        status, body = owner.put_state(space_id, MUTE_ALL, "", {"v": 1, "enabled": enabled})
        assert status == 200, body

    change = Change(
        "mute_all",
        apply=lambda: mute_all(True),
        undo=lambda: mute_all(False),
        done=lambda: muted(hs1, rooms),
        total=len(rooms),
    )
    at_kill, seconds = kill_half_way(hs1, change)
    report(change, at_kill, seconds, hs1)


def how_far(server: Homeserver, owner: User) -> str:
    """What the database has of the only community of an account."""
    space_id = sql(
        server, f"SELECT space_id FROM usir_community_spaces WHERE owner = '{owner.user_id}'"
    )
    if not space_id:
        return "nothing"
    settings, channels = (
        sql(server, f"SELECT count(*) FROM {what} AND {column} = '{space_id}'")
        for what, column in (
            (f"current_state_events WHERE type = '{SETTINGS}'", "room_id"),
            ("usir_community_channels WHERE room_id IS NOT NULL", "space_id"),
        )
    )
    return f"the space and {channels} channels" if settings == "1" else "a space without settings"


@pytest.mark.parametrize("delay", CREATION_DELAYS_S)
def test_a_creation_cut_off_by_a_restart_makes_one_community(
    hs1: Homeserver, stamp: str, delay: float
) -> None:
    """The app gets no answer, and sends the same request until it gets one. However far the
    server had come, there is one community then, and it is whole."""
    owner = hs1.login(f"founder{stamp}")
    body = {"v": 1, "name": "断电", "join_mode": "open", "request_id": f"r-{stamp}"}

    def send() -> str | None:
        try:
            status, answer = owner.call("POST", "/_usir/client/v1/communities", body)
        except OSError:  # no answer
            return None
        return str(answer["space_id"]) if status == 200 else None

    with ThreadPoolExecutor(1) as pool:
        first = pool.submit(send)
        time.sleep(delay)
        kill(hs1)
        answered = first.result()
    stage = how_far(hs1, owner)
    start(hs1)
    space_id = wait_for("an answer", send)
    assert answered in (None, space_id)
    rooms = {space_id, *owner.channels(space_id).values()}
    wait_for("the owner in every room", lambda: rooms <= owner.joined_rooms())
    assert send() == space_id
    assert owner.joined_rooms() == rooms and len(rooms) == 4
    print(f"\nMEASURE creation killed after {delay} s: the database had {stage}")
