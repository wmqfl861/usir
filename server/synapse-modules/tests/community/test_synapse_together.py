# SPDX-License-Identifier: AGPL-3.0-only
"""Many who come into a channel at once (``community.together``), on two real servers: what
Synapse makes of it, and what the other server and the phones get."""

from __future__ import annotations

import re
import sqlite3
from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from types import SimpleNamespace
from typing import Any

import pytest
from test_synapse_two_servers import CHANNELS, V3, comes_in, late_channel, scrolls_back_to
from two_synapses import HS1, HS2, Server, servers
from wp2_synapse import User, create, login, module_errors, q, wait_for

pytestmark = pytest.mark.integration


def let_in(owner: User, user: User, space_id: str) -> None:
    status, answer = owner.call(
        "POST", f"{V3}/rooms/{q(space_id)}/invite", {"user_id": user.user_id}
    )
    assert status == 200, answer
    comes_in(user, space_id)


def members(user: User, room_id: str) -> dict[str, Any]:
    """Who is in a room, as the server of a user who is in there sees it."""
    status, answer = user.call("GET", f"{V3}/rooms/{q(room_id)}/joined_members")
    assert status == 200, answer
    return dict(answer["joined"])


def in_order(server: Server, room_id: str) -> list[tuple[str, str]]:
    """What became of everybody in a room, in the order in which its server stored it."""
    asked = (
        "SELECT m.user_id, m.membership FROM room_memberships m JOIN events e USING (event_id)"
        " WHERE m.room_id = ? ORDER BY e.stream_ordering"
    )
    with sqlite3.connect(f"file:{server.api.database}?mode=ro", uri=True) as db:
        return [(str(user), str(how)) for user, how in db.execute(asked, (room_id,))]


def at_once(server: Server, since: int = 0) -> list[int]:
    """How many came into a channel together, each time."""
    log = server.api.log.read_text(encoding="utf-8", errors="replace")[since:]
    return [int(n) for n in re.findall(r"let (\d+) members into a channel at once", log)]


class Phone:
    """An app that stays connected."""

    def __init__(self, user: User) -> None:
        self._user = user
        self._since = self._sync("timeout=0")["next_batch"]

    def _sync(self, how: str) -> dict[str, Any]:
        status, answer = self._user.call("GET", f"{V3}/sync?{how}")
        assert status == 200, answer
        return dict(answer)

    def sees_a_new_room(self, known: set[str]) -> tuple[str, dict[str, Any]]:
        """The next room that it is told of, and what it is told."""
        while True:
            new = self._sync(f"timeout=25000&since={q(self._since)}")
            self._since = new["next_batch"]
            for room_id, room in new.get("rooms", {}).get("join", {}).items():
                if room_id not in known:
                    return room_id, room


@pytest.fixture(scope="module")
def two(tmp_path_factory: pytest.TempPathFactory) -> Iterator[SimpleNamespace]:
    with servers(tmp_path_factory.mktemp("together"), HS1, HS2) as (here, there):
        yield SimpleNamespace(here=here, there=there)


def test_everybody_is_in_a_new_encrypted_channel_before_the_owner(two: SimpleNamespace) -> None:
    owner, admin = login(two.here.api, "aa"), login(two.here.api, "ab")
    ordinary = [login(two.here.api, f"m{i}") for i in range(6)]
    bob = login(two.there.api, "bob")
    space_id, channels = create(owner, join_mode="approval")
    for user in (admin, *ordinary, bob):
        let_in(owner, user, space_id)
    status, answer = owner.put_state(
        space_id, "org.usir.community.roles", "", {"v": 1, "admins": [admin.user_id]}
    )
    assert status == 200, answer
    people = [owner, admin, *ordinary]
    known = {space_id, *channels.values()}
    phones = [Phone(user) for user in people]
    with ThreadPoolExecutor(len(phones)) as pool:
        told = [pool.submit(phone.sees_a_new_room, known) for phone in phones]
        listed = owner.state(space_id)[CHANNELS, ""]["content"]["channels"]
        late = {"key": "late", "name": "后来的", "kind": "chat", "order": 9}
        owner.put_state(space_id, CHANNELS, "", {"v": 1, "channels": [*listed, late]})
        # At once, not only when their request has been open for long enough.
        rooms = {room_id for room_id, _ in (each.result(timeout=20) for each in told)}
    [channel] = rooms
    assert channel == late_channel(owner, space_id)
    came = [each for each in in_order(two.here, channel) if "usir-service" not in each[0]]
    assert set(came[:-3]) == {(user.user_id, "join") for user in ordinary}
    assert came[-3] == (bob.user_id, "invite")
    assert set(came[-2:]) == {(owner.user_id, "join"), (admin.user_id, "join")}
    assert max(at_once(two.here), default=0) > 1
    # Their phones know that they are in there, and whose channel it is.
    for user, each in zip(people, told, strict=True):
        _, room = each.result()
        events = [*room["state"]["events"], *room["timeline"]["events"]]
        mine = {e["content"]["membership"] for e in events if e.get("state_key") == user.user_id}
        assert mine == {"join"}
        assert any(event["type"] == "m.room.create" for event in events)
    # What the last of them writes, the first one reads, and somebody of the other server.
    comes_in(bob, channel)
    status, sent = ordinary[-1].send_text(channel, "都在吗")
    assert status == 200, sent
    for user in (ordinary[0], owner, bob):
        wait_for(
            "the message",
            lambda user=user: scrolls_back_to(user, channel, sent["event_id"]),
        )
    assert members(owner, channel) == members(bob, channel)
    assert {user.user_id for user in (*people, bob)} < members(bob, channel).keys()


def test_the_other_server_knows_who_came_in_together(two: SimpleNamespace) -> None:
    owner, bea = login(two.here.api, "opener"), login(two.there.api, "bea")
    space_id, channels = create(owner)
    everywhere = {space_id, *channels.values()}
    for room_id in (space_id, *channels.values()):
        comes_in(bea, room_id)
    before = len(two.here.api.log.read_text(encoding="utf-8", errors="replace"))
    people = list[User]()
    while max(at_once(two.here, before), default=0) < 2:
        assert len(people) < 30, "they come in one by one"
        more = [login(two.here.api, f"n{len(people) + i:02}") for i in range(6)]
        with ThreadPoolExecutor(len(more)) as pool:
            list(pool.map(lambda user: comes_in(user, space_id), more))
        people += more
        for user in more:
            wait_for("them everywhere", lambda user=user: everywhere <= user.joined_rooms() or None)
    everybody = {user.user_id for user in people}
    general = channels["general"]
    wait_for(
        "all of them on the other server",
        lambda: everybody < members(bea, general).keys() or None,
    )
    for user in (people[0], people[-1]):
        status, sent = user.send_text(general, "你好")
        assert status == 200, sent
        wait_for("the message", lambda sent=sent: scrolls_back_to(bea, general, sent["event_id"]))
    assert members(bea, general) == members(owner, general)


def test_a_suspended_member_holds_up_nobody(two: SimpleNamespace) -> None:
    owner = login(two.here.api, "host")
    people = [login(two.here.api, f"p{i}") for i in range(5)]
    space_id, _ = create(owner, join_mode="approval")
    for user in people:
        let_in(owner, user, space_id)

    def suspend(on: bool) -> None:
        two.here.stop()
        with sqlite3.connect(two.here.api.database) as db:
            asked = "UPDATE users SET suspended = ? WHERE name = ?"
            db.execute(asked, (on, people[2].user_id))
        two.here.start()

    suspend(True)
    listed = owner.state(space_id)[CHANNELS, ""]["content"]["channels"]
    late = {"key": "late", "name": "后来的", "kind": "chat", "order": 9}
    owner.put_state(space_id, CHANNELS, "", {"v": 1, "channels": [*listed, late]})
    others = {user.user_id for user in (owner, *people) if user is not people[2]}
    channel = wait_for("the channel", lambda: late_channel(owner, space_id))
    wait_for(
        "the others",
        lambda: others <= {user for user, _ in in_order(two.here, channel)} or None,
    )
    assert (people[2].user_id, "join") not in in_order(two.here, channel)
    suspend(False)
    wait_for("whoever was left", lambda: people[2].user_id in members(owner, channel) or None)


def test_nothing_went_wrong(two: SimpleNamespace) -> None:
    for server in (two.here, two.there):
        assert module_errors(server.api) == []
