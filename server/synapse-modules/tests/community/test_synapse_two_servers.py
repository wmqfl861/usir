# SPDX-License-Identifier: AGPL-3.0-only
"""What takes another server, on two real ones (``two_synapses``): one of them goes back to a
backup, and the other one knows more than it does (``common.lost_rooms``, ``common.beginnings``,
``community.recovery``). A third one knows no more than the first. And two that come into a
community at the same moment (``community.introductions``)."""

from __future__ import annotations

from collections.abc import Iterator
from concurrent.futures import ThreadPoolExecutor
from functools import partial
from types import SimpleNamespace

import pytest
from two_synapses import HS1, HS2, HS3, servers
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


def comes_in(user: User, room_id: str) -> None:
    status, answer = user.call("POST", f"{V3}/join/{q(room_id)}?server_name={HS1}", {})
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
    since = ""

    def has_it() -> bool | None:
        nonlocal since
        status, answer = user.call("GET", f"{V3}/sync?timeout=0{since}")
        assert status == 200, answer
        since = f"&since={q(answer['next_batch'])}"
        room = answer.get("rooms", {}).get("join", {}).get(room_id, {"timeline": {"events": []}})
        return any(event["event_id"] == event_id for event in room["timeline"]["events"]) or None

    wait_for("a message to arrive", has_it)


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
