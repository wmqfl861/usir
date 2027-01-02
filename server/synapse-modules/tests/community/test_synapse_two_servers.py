# SPDX-License-Identifier: AGPL-3.0-only
"""What takes another server, on two real ones (``two_synapses``): one of them goes back to a
backup, and the other one knows more than it does (``common.lost_rooms``, ``common.beginnings``,
``community.recovery``). A third one knows no more than the first. And two that come into a
community at the same moment, or are taken out of it again at once
(``community.introductions``, ``community.removals``), or who say no as soon as they are invited
(``community.crossings``)."""

from __future__ import annotations

import signal
import sqlite3
import time
from collections.abc import Callable, Iterator
from concurrent.futures import ThreadPoolExecutor
from functools import partial
from pathlib import Path
from types import SimpleNamespace
from typing import Any

import pytest
from two_synapses import HS1, HS2, HS3, Server, servers
from wp2_synapse import User, create, login, module_errors, q, status_of, wait_for

pytestmark = pytest.mark.integration

V3 = "/_matrix/client/v3"
CHANNELS = "org.usir.community.channels"
MEMBER = "m.room.member"


def asks_to_chat(user: User, invited: User) -> str:
    """A private chat as the app creates it (usir_synapse/dm/template.py)."""
    encryption = {"algorithm": "m.megolm.v1.aes-sha2"}
    body = {
        "invite": [invited.user_id],
        "is_direct": True,
        "initial_state": [
            {"type": "m.room.encryption", "state_key": "", "content": encryption},
            {"type": "org.usir.dm", "state_key": "", "content": {"v": 1}},
        ],
    }
    status, answer = user.call("POST", f"{V3}/createRoom", body)
    assert status == 200, answer
    return str(answer["room_id"])


def comes_in(user: User, room_id: str, through: str = HS1) -> None:
    status, answer = user.call("POST", f"{V3}/join/{q(room_id)}?server_name={through}", {})
    assert status == 200, answer
    # This is answered once their server has all of the room.
    assert user.call("GET", f"{V3}/rooms/{q(room_id)}/members")[0] == 200


def adds_a_channel(owner: User, space_id: str) -> str:
    """Its room, once the owner is in there."""
    listed = owner.state(space_id)[CHANNELS, ""]["content"]["channels"]
    late = {"key": "late", "name": "后来的", "kind": "chat", "order": 9}
    status, answer = owner.put_state(space_id, CHANNELS, "", {"v": 1, "channels": [*listed, late]})
    assert status == 200, answer
    wait_for("the channel", lambda: is_in_the_late_channel(owner, space_id))
    return str(late_channel(owner, space_id))


def late_channel(owner: User, space_id: str) -> str | None:
    room_id = ((status_of(owner, space_id) or {}).get("channels") or {}).get("late")
    return None if room_id is None else str(room_id)


def is_in_the_late_channel(owner: User, space_id: str) -> bool | None:
    return late_channel(owner, space_id) in owner.joined_rooms() or None


def writes(user: User, room_id: str) -> str:
    """Returns the ID of the message."""
    status, answer = user.send_text(room_id, "还在吗")
    assert status == 200, answer
    return str(answer["event_id"])


def scrolls_back_to(user: User, room_id: str, event_id: str) -> bool | None:
    """Whether somebody finds this message."""
    path, start = f"{V3}/rooms/{q(room_id)}/messages?dir=b&limit=50", ""
    while True:
        status, page = user.call("GET", path + start)
        assert status == 200, page
        if any(event["event_id"] == event_id for event in page["chunk"]):
            return True
        if "end" not in page:
            return None
        start = f"&from={q(page['end'])}"


def is_sent(user: User, room_id: str, event_id: str) -> None:
    """Somebody gets this message. They do not scroll back: with that, their server would ask
    for what it misses."""
    nothing = {"timeline": {"events": []}}

    def has_it(new: dict[str, Any]) -> bool:
        room = new.get("rooms", {}).get("join", {}).get(room_id, nothing)
        return any(event["event_id"] == event_id for event in room["timeline"]["events"])

    gets(user, has_it)


def is_told(user: User, kind: str) -> None:
    """A device of theirs gets a message of this kind."""
    gets(
        user,
        lambda new: any(m["type"] == kind for m in new.get("to_device", {}).get("events", [])),
    )


def gets(user: User, it: Callable[[dict[str, Any]], bool]) -> None:
    since = ""

    def is_new() -> bool | None:
        nonlocal since
        status, answer = user.call("GET", f"{V3}/sync?timeout=0{since}")
        assert status == 200, answer
        since = f"&since={q(answer['next_batch'])}"
        return it(answer) or None

    wait_for("a message to arrive", is_new)


@pytest.fixture(scope="module")
def restored(tmp_path_factory: pytest.TempPathFactory) -> Iterator[SimpleNamespace]:
    """ann's server has gone back to a backup. bob of the other one came into her rooms after
    that was made. He had been invited to some before. What she had written until he came in is
    nowhere any more: his server has only the last of it, without what the room was like then.
    To where he had not been invited, cat of the third one has come since the restore."""
    names = (HS1, HS2, HS3)
    with servers(tmp_path_factory.mktemp("restored"), *names) as (here, there, elsewhere):
        ann, bob = login(here.api, "ann"), login(there.api, "bob")
        cat = login(elsewhere.api, "cat")
        chat = asks_to_chat(ann, bob)
        space_id, channels = create(ann)
        body = {"user_id": bob.user_id}
        assert ann.call("POST", f"{V3}/rooms/{q(space_id)}/invite", body)[0] == 200
        other_space, other_channels = create(ann)
        here.back_up()
        for room_id in (chat, channels["general"]):
            writes(ann, room_id)
            writes(ann, room_id)
        for room_id in (chat, space_id, channels["general"], other_space):
            comes_in(bob, room_id)
        late = adds_a_channel(ann, other_space)
        writes(ann, late)
        writes(ann, late)
        for room_id in (other_channels["general"], late):
            comes_in(bob, room_id)
        told = writes(bob, late)
        here.bring_back()
        for room_id in (other_space, other_channels["general"]):
            comes_in(cat, room_id)
        yield SimpleNamespace(
            here=here,
            there=there,
            ann=ann,
            bob=bob,
            cat=cat,
            chat=chat,
            space_id=space_id,
            general=channels["general"],
            other_space=other_space,
            other_general=other_channels["general"],
            late=late,
            told=told,
        )
        assert [module_errors(server.api) for server in (here, there, elsewhere)] == [[]] * 3


def test_who_came_in_since_the_backup_gets_what_is_written_here(
    restored: SimpleNamespace,
) -> None:
    """This server takes bob for invited still. He writes nothing, so nothing comes from his
    server that would tell it better."""
    ann, bob = restored.ann, restored.bob
    said = {room_id: writes(ann, room_id) for room_id in (restored.chat, restored.general)}
    for room_id, event_id in said.items():
        is_sent(bob, room_id, event_id)
    for room_id in (restored.chat, restored.space_id, restored.general):
        member = ann.state(room_id)[MEMBER, bob.user_id]
        assert member["content"]["membership"] == "join"


def test_a_channel_created_since_the_backup_is_the_one_that_the_others_have(
    restored: SimpleNamespace,
) -> None:
    """Were there a new one instead, his server would delete the other one, with what was
    written in there. Nobody from elsewhere was in this community when the backup was made: his
    server is asked once he writes. Until then he is known nowhere here, and that of cat knows
    nothing of him either. Nobody takes him out of a channel for that."""
    ann, bob, cat, late = restored.ann, restored.bob, restored.cat, restored.late
    assert late_channel(ann, restored.other_space) is None
    is_sent(ann, restored.other_general, writes(bob, restored.other_general))
    wait_for("ann to be in the channel", lambda: is_in_the_late_channel(ann, restored.other_space))
    assert late_channel(ann, restored.other_space) == late
    for one, other in ((ann, bob), (bob, ann)):
        is_sent(other, late, writes(one, late))
    wait_for("what bob had written", lambda: scrolls_back_to(ann, late, restored.told))
    for room_id in (restored.other_space, restored.other_general):
        there = {
            who
            for (kind, who), event in ann.state(room_id).items()
            if kind == MEMBER and event["content"]["membership"] == "join"
        }
        assert {bob.user_id, cat.user_id} <= there and room_id in bob.joined_rooms()


def test_two_servers_that_come_in_at_the_same_moment_know_of_each_other(
    restored: SimpleNamespace,
) -> None:
    """In the list of members of the space: whoever is not in it there gets no keys."""
    bob, cat = restored.bob, restored.cat
    space_id, _ = create(restored.ann)
    with ThreadPoolExecutor(2) as pool:
        list(pool.map(partial(comes_in, room_id=space_id), (bob, cat)))
    for one, other in ((bob, cat), (cat, bob)):
        is_there = partial(has_come_in, one, space_id, other)
        wait_for("the one to hear of the other", is_there, timeout_s=10)


def has_come_in(user: User, room_id: str, other: User) -> bool | None:
    """Whether a user's server knows somebody else in the room."""
    member = user.state(room_id).get((MEMBER, other.user_id))
    return (member is not None and member["content"]["membership"] == "join") or None


def test_who_is_removed_as_soon_as_they_come_in_gets_to_know_it(
    restored: SimpleNamespace,
) -> None:
    """When their server is sent the removal it does not know the room yet."""
    ann, bob = restored.ann, restored.bob
    space_id, _ = create(ann)
    with ThreadPoolExecutor(1) as pool:
        path = f"{V3}/join/{q(space_id)}?server_name={HS1}"
        joined = pool.submit(bob.call, "POST", path, {})
        removes(ann, space_id, bob)
        assert joined.result()[0] == 200
    knows_it = partial(is_out, bob, space_id)
    wait_for("the removal to arrive", knows_it, timeout_s=40)
    # This is answered once their server has all of the room.
    assert bob.call("GET", f"{V3}/rooms/{q(space_id)}/members")[0] == 200


def test_their_server_may_ask_what_the_room_was_like_before_the_join_and_no_more(
    restored: SimpleNamespace,
) -> None:
    """It may not have got to that while they were in there."""
    ann, bob = restored.ann, restored.bob
    space_id, _ = create(ann)
    comes_in(bob, space_id)
    removes(ann, space_id, bob)
    wait_for("the removal to arrive", partial(is_out, bob, space_id), timeout_s=40)
    status, answer = ann.put_state(space_id, "m.room.topic", "", {"topic": "新的"})
    assert status == 200, answer
    later, state = answer["event_id"], ann.state(space_id)
    removal, member = (state[MEMBER, user.user_id]["event_id"] for user in (bob, ann))
    before = what_the_join_follows(restored, space_id)
    api, room = "/_matrix/federation/v1", q(space_id)

    def asks(path: str) -> tuple[int, Any]:
        status, answer = restored.there.ask(restored.here, f"{api}/{path}")
        return status, answer

    status, answer = asks(f"state_ids/{room}?event_id={q(before)}")
    assert status == 200, answer
    assert member in answer["pdu_ids"]
    assert not {removal, later} & {*answer["pdu_ids"], *answer["auth_chain_ids"]}
    assert asks(f"state/{room}?event_id={q(before)}")[0] == 200
    assert asks(f"event/{q(member)}")[0] == 200
    assert asks(f"event_auth/{room}/{q(removal)}")[0] == 200
    for path in (
        f"event/{q(later)}",
        f"event_auth/{room}/{q(later)}",
        f"state_ids/{room}?event_id={q(later)}",
        f"state_ids/{room}?event_id={q(removal)}",
        f"state/{room}?event_id={q(removal)}",
        f"backfill/{room}?v={q(before)}&limit=10",
        f"timestamp_to_event/{room}?ts={int(time.time() * 1000)}&dir=b",
    ):
        assert asks(path)[0] == 403, path


def test_who_declines_as_soon_as_they_are_invited_is_not_invited_any_more(
    restored: SimpleNamespace,
) -> None:
    """Their server hears of the invitation before it is part of the space."""
    ann = restored.ann
    space_id, _ = create(ann, join_mode="invite")
    with ThreadPoolExecutor(1) as pool:
        for number in range(3):
            guest = login(restored.there.api, f"guest{number}")
            path, whom = f"{V3}/rooms/{q(space_id)}/invite", {"user_id": guest.user_id}
            invited = pool.submit(ann.call, "POST", path, whom)
            declines(guest, space_id)
            assert invited.result()[0] == 200
            now = ann.state(space_id)[MEMBER, guest.user_id]
            assert (now["sender"], now["content"]["membership"]) == (guest.user_id, "leave")


def test_a_server_that_was_away_gets_what_was_written_as_soon_as_it_is_back(
    tmp_path: Path,
) -> None:
    """The others wait ten minutes before they try it again, and then longer and longer. It says
    hello to them (``common.reconnect``), and with that it does not wait for them either.
    Everybody of bob's server has left ann's community meanwhile (``community.removals``)."""
    with servers(tmp_path, HS1, HS2) as (one, other):
        for server in (one, other):  # as Synapse does it by itself, but for the first minutes
            server.federation = {"max_long_retries": 1, "max_long_retry_delay": "1s"}
            server.stop()
            server.start()
        ann, bob, ben = login(one.api, "ann"), login(other.api, "bob"), login(other.api, "ben")
        chat, (space_id, _) = asks_to_chat(ann, bob), create(ann)
        wait_for("the invitation", lambda: joins(bob, chat))
        is_sent(bob, chat, writes(ann, chat))
        is_sent(ann, chat, writes(bob, chat))
        for user in (bob, ben):
            comes_in(user, space_id)
        one.stop()
        from_bob = writes(bob, chat)
        for user in (ben, bob):
            assert user.call("POST", f"{V3}/rooms/{q(space_id)}/leave", {})[0] == 200
        wait_for("bob's server to give up", lambda: waits_for(other, one))
        other.stop()
        one.start()
        from_ann = writes(ann, chat)
        wait_for("ann's server to give up", lambda: waits_for(one, other))
        other.start()
        is_sent(bob, chat, from_ann)
        is_sent(ann, chat, from_bob)
        for user in (ben, bob):
            wait_for("the leave", partial(has_left, ann, space_id, user))


def has_left(member: User, room_id: str, user: User) -> bool | None:
    """According to the server of somebody who is in there."""
    now = member.state(room_id).get((MEMBER, user.user_id), {"content": {}})
    return now["content"].get("membership") == "leave" or None


def test_what_goes_to_a_server_for_the_first_time_is_there_once_it_is_back(
    tmp_path: Path,
) -> None:
    """What ann's server had for the two others when it was started again itself it sends them all
    the same: bob's the first message and that a community of ann's is closed, cat's what became
    of her application. cat is in no room that ann is in, and still her server says hello to
    ann's. Where nobody has said hello yet, a join is tried all the same."""
    with servers(tmp_path, HS1, HS2, HS3) as (one, bobs, cats):
        for server in (one, bobs, cats):
            server.federation = {"max_long_retries": 1, "max_long_retry_delay": "1s"}
            server.stop()
            server.start()
        ann, bob, cat = login(one.api, "ann"), login(bobs.api, "bob"), login(cats.api, "cat")
        chat, (space_id, _) = asks_to_chat(ann, bob), create(ann, join_mode="approval")
        closed, _ = create(ann)
        comes_in(bob, closed)
        club = {"v": 1, "name": "读书会", "join_mode": "open"}
        status, bobs_club = bob.call("POST", "/_usir/client/v1/communities", club)
        assert status == 200, bobs_club
        wait_for("the invitation", lambda: joins(bob, chat))
        assert cat.call("POST", f"{V3}/knock/{q(space_id)}?server_name={HS1}", {})[0] == 200
        bobs.stop()
        cats.stop()
        first, refused = writes(ann, chat), {"user_id": cat.user_id}
        assert ann.call("POST", f"{V3}/rooms/{q(space_id)}/kick", refused)[0] == 200
        now = {"v": 1, "dissolved_ts": time.time_ns() // 1_000_000}
        assert ann.put_state(closed, "org.usir.community.dissolved", "", now)[0] == 200
        wait_for("everybody to be out of there", partial(is_closed, one, closed))
        for server in (bobs, cats):
            wait_for("ann's server to give up", partial(waits_for, one, server))
        one.stop()
        one.start()
        bobs.start()
        comes_in(ann, bobs_club["space_id"], HS2)
        is_sent(bob, chat, first)
        wait_for("bob to be out of it", lambda: closed not in bob.joined_rooms() or None)
        cats.start()
        is_told(cat, "org.usir.community.application_closed")


def is_closed(server: Server, space_id: str) -> bool | None:
    """Whether this server has taken everybody out of a community of its own."""
    with sqlite3.connect(f"file:{server.api.database}?mode=ro", uri=True) as db:
        query = "SELECT state FROM usir_community_spaces WHERE space_id = ?"
        return db.execute(query, (space_id,)).fetchall() == [("dissolved",)] or None


def test_who_declined_while_the_other_server_was_away_is_not_waited_for_once_it_is_back(
    tmp_path: Path,
) -> None:
    """Their own server lets them go at once, and tells the other one when it says hello
    (``common.withdrawals``), also if it was started again itself meanwhile. dan was in the
    community before, and eve still is. The last that ann's server does is to invite him again:
    his hears of it, but the room there does not."""
    with servers(tmp_path, HS1, HS2) as (one, other):
        ann = login(one.api, "ann")
        bob, ben, cat = (login(other.api, name) for name in ("bob", "ben", "cat"))
        dan, eve = login(other.api, "dan"), login(other.api, "eve")
        again, _ = create(ann)
        for user in (dan, eve):
            comes_in(user, again)
        assert dan.call("POST", f"{V3}/rooms/{q(again)}/leave", {})[0] == 200
        wait_for("dan to be out", partial(has_left, ann, again, dan))
        chat = asks_to_chat(ann, bob)
        club, by_application = (create(ann, join_mode=mode)[0] for mode in ("invite", "approval"))
        path, whom = f"{V3}/rooms/{q(club)}/invite", {"user_id": ben.user_id}
        assert ann.call("POST", path, whom)[0] == 200
        knock = f"{V3}/knock/{q(by_application)}?server_name={HS1}"
        assert cat.call("POST", knock, {"reason": "喜欢读书"})[0] == 200
        path, whom = f"{V3}/rooms/{q(again)}/invite", {"user_id": dan.user_id}
        assert ann.call("POST", path, whom)[0] == 200
        one.stop(how=signal.SIGKILL)
        for user, room_id in ((cat, by_application), (ben, club), (dan, again)):
            assert user.call("POST", f"{V3}/rooms/{q(room_id)}/leave", {})[0] == 200
        other.stop()
        other.start()
        assert bob.call("POST", f"{V3}/rooms/{q(chat)}/leave", {})[0] == 200
        one.start()
        for user, room_id in ((cat, by_application), (ben, club), (bob, chat), (dan, again)):
            wait_for("the answer", partial(has_left, ann, room_id, user))
        dans, left = (MEMBER, dan.user_id), ann.state(again)[MEMBER, dan.user_id]["event_id"]
        wait_for("eve", lambda: eve.state(again)[dans]["event_id"] == left or None)
        # cat applies once more, and after that nobody can. ben is the first of their server who
        # comes in, and before that one hears who else is in there, the other one goes away again.
        assert cat.call("POST", knock, {"reason": "还是想来"})[0] == 200
        before = ann.state(by_application)["org.usir.community", ""]["content"]
        now = {**before, "join_mode": "invite"}
        assert ann.put_state(by_application, "org.usir.community", "", now)[0] == 200
        wait_for("the rule", partial(only_who_is_invited, ann, by_application))
        path, whom = f"{V3}/rooms/{q(by_application)}/invite", {"user_id": ben.user_id}
        assert ann.call("POST", path, whom)[0] == 200
        wait_for("ben", partial(joins, ben, by_application))
        one.stop(how=signal.SIGKILL)
        assert cat.call("POST", f"{V3}/rooms/{q(by_application)}/leave", {})[0] == 200
        one.start()
        wait_for("the answer", partial(has_left, ann, by_application, cat))


def only_who_is_invited(owner: User, room_id: str) -> bool | None:
    rule = owner.state(room_id)["m.room.join_rules", ""]["content"]["join_rule"]
    return rule == "invite" or None


def joins(user: User, room_id: str) -> bool | None:
    return user.call("POST", f"{V3}/join/{q(room_id)}", {})[0] == 200 or None


def waits_for(server: Server, other: Server) -> bool | None:
    """Whether it leaves the other one alone for ten minutes."""
    with sqlite3.connect(f"file:{server.api.database}?mode=ro", uri=True) as db:
        rows = db.execute(
            "SELECT retry_interval FROM destinations WHERE destination = ?", (other.name,)
        ).fetchall()
    return rows == [(600_000,)] or None


def declines(user: User, room_id: str) -> None:
    """In the moment in which their server hears of the invitation."""
    for _ in range(3000):
        if user.call("POST", f"{V3}/rooms/{q(room_id)}/leave", {})[0] == 200:
            return
        time.sleep(0.001)
    raise AssertionError("nobody was invited")


def what_the_join_follows(restored: SimpleNamespace, room_id: str) -> str:
    """The event before bob's join, according to ann's server."""
    with sqlite3.connect(f"file:{restored.here.api.database}?mode=ro", uri=True) as db:
        [(event_id,)] = db.execute(
            "SELECT prev_event_id FROM event_edges JOIN room_memberships AS m USING (event_id)"
            " WHERE m.room_id = ? AND m.user_id = ? AND m.membership = 'join'",
            (room_id, restored.bob.user_id),
        )
    return str(event_id)


def removes(owner: User, room_id: str, user: User) -> None:
    """In the moment in which they have come in."""
    for _ in range(1000):
        path = f"{V3}/rooms/{q(room_id)}/kick"
        if owner.call("POST", path, {"user_id": user.user_id})[0] == 200:
            return
        time.sleep(0.01)
    raise AssertionError("nobody came in")


def is_out(user: User, room_id: str) -> bool | None:
    return room_id not in user.joined_rooms() or None
