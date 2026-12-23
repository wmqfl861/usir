# SPDX-License-Identifier: AGPL-3.0-only
"""A member of another server is removed, and their own server does not get to know it.

Once nobody of a server is in a room any more, Synapse tells that server nothing more about
it: not what it needs to make sense of the removal, and the removal itself not a second time.
On a server that does not know, the user sees the community as before and writes into it, and
nobody gets that. Verification report 04, finding 19."""

from __future__ import annotations

from typing import Any

from harness import (
    MEMBER,
    Homeserver,
    User,
    ask_as,
    back_up,
    bring_back,
    compose,
    now_ms,
    q,
    sql,
    start,
    store_tunables,
    wait_for,
    wait_healthy,
)
from test_federation import SETTLE_S, community, join_everything, memberships

#: A user is in the channels for at most this long after they are out of the space
#: (``GRACE_MS`` in community/departures.py), and a little longer.
LEFT_S = 90


def completed(server: Homeserver, rooms: list[str]) -> None:
    """Wait until the server has everything about the rooms that one of its users joined."""
    names = ", ".join(f"'{room_id}'" for room_id in rooms)
    partial = f"SELECT count(*) FROM partial_state_rooms WHERE room_id IN ({names})"
    wait_for(f"{server.service} to know the rooms", lambda: int(sql(server, partial)) == 0, 60)


def removed(owner: User, space_id: str, channels: dict[str, str], user_id: str) -> None:
    """The owner removes a member, and hs1 takes them out of every channel."""
    assert owner.act(space_id, "kick", user_id)[0] == 200
    wait_for(
        "the member to be out of every channel",
        lambda: memberships(owner, channels, user_id) == {"leave"},
        SETTLE_S,
    )


def restart_with(server: Homeserver, tunables: dict[str, Any]) -> None:
    """While the other server is down."""
    store_tunables(server, tunables)
    compose("restart", server.service)
    wait_healthy(server)


def heard(user: User, room_id: str, event_id: str) -> bool:
    path = f"/_matrix/client/v3/rooms/{q(room_id)}/event/{q(event_id)}"
    return user.call("GET", path)[0] == 200


def test_a_server_that_was_down_learns_that_its_user_was_removed(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    """hs1 is restarted meanwhile and has only one event of each room for hs2, as after an
    hour. In every room something else happened before the removal and since: a new member
    joined them all and left again, and more was said in one than a server gets with one
    question."""
    owner, space_id, channels = community(hs1, stamp)
    rita = hs2.login(f"rita{stamp}")
    join_everything(rita, space_id, channels, hs1.name)
    completed(hs2, [space_id, *channels.values()])
    compose("stop", hs2.service)
    try:
        nico = hs1.login(f"nico{stamp}")
        assert nico.join(space_id)[0] == 200
        wait_for("nico everywhere", lambda: {space_id, *channels.values()} <= nico.joined_rooms())
        for n in range(25):
            assert owner.send_text(channels["general"], f"没有人在听 {n}")[0] == 200
        removed(owner, space_id, channels, rita.user_id)
        assert nico.leave(space_id)[0] == 200
        wait_for("nico to be out", lambda: not nico.joined_rooms(), SETTLE_S)
        assert owner.send_text(channels["general"], "她走了以后")[0] == 200
        compose("restart", hs1.service)
        wait_healthy(hs1)
    finally:
        start(hs2)
    wait_for("rita out of everything on hs2", lambda: not rita.joined_rooms(), SETTLE_S)


def test_a_channel_is_left_when_what_came_before_the_removal_is_gone(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    """hs2 is down for longer than hs1 keeps the messages of a chat channel. It can make sense
    of the removal from the space only, and has its user leave the channel. When they are back
    in the community, they can talk there again."""
    owner, space_id, channels = community(hs1, stamp, retention_days=7)
    chat = channels["general"]
    rita = hs2.login(f"rita{stamp}")
    join_everything(rita, space_id, channels, hs1.name)
    completed(hs2, [space_id, *channels.values()])
    compose("stop", hs2.service)
    try:
        assert owner.send_text(chat, "没有人在听")[0] == 200
        removed(owner, space_id, channels, rita.user_id)
        days = {"retention.day_ms": 1000, "retention.interval_s": 5}
        restart_with(hs1, days)
        said = f"SELECT count(*) FROM events WHERE room_id = '{chat}' AND type = 'm.room.message'"
        wait_for("the message to expire", lambda: int(sql(hs1, said)) == 0)
        restart_with(hs1, dict.fromkeys(days))
    finally:
        start(hs2)
    wait_for("rita out of everything on hs2", lambda: not rita.joined_rooms(), LEFT_S)

    join_everything(rita, space_id, channels, hs1.name)
    status, sent = rita.send_text(chat, "我回来了")
    assert status == 200, sent
    wait_for("her message on hs1", lambda: heard(owner, chat, sent["event_id"]), SETTLE_S)
    status, sent = owner.send_text(chat, "欢迎回来")
    assert status == 200, sent
    wait_for("the answer on hs2", lambda: heard(rita, chat, sent["event_id"]), SETTLE_S)


def test_a_server_restored_from_a_backup_is_told_again_that_its_user_was_removed(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    """The backup is from before the removal, and hs1 has no reason to say it again until the
    user writes."""
    owner, space_id, channels = community(hs1, stamp)
    everywhere = {space_id, *channels.values()}
    rita = hs2.login(f"rita{stamp}")
    join_everything(rita, space_id, channels, hs1.name)
    completed(hs2, sorted(everywhere))
    back_up(hs2)
    removed(owner, space_id, channels, rita.user_id)
    wait_for("rita out of everything on hs2", lambda: not rita.joined_rooms(), SETTLE_S)
    bring_back(hs2)
    assert rita.joined_rooms() == everywhere
    status, body = rita.send_text(channels["general"], "有人吗")
    assert status == 200, body
    wait_for("rita out of everything on hs2 again", lambda: not rita.joined_rooms(), SETTLE_S)
    last = (
        "SELECT sender FROM local_current_membership JOIN events USING (event_id)"
        f" WHERE user_id = '{rita.user_id}' AND local_current_membership.room_id = '{space_id}'"
    )
    assert sql(hs2, last) == owner.user_id


def test_a_server_gets_what_came_before_the_removal_and_nothing_else(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    """hs2 asks for everything that the server of a member may ask for."""
    owner, space_id, channels = community(hs1, stamp)
    chat = channels["general"]
    rita = hs2.login(f"rita{stamp}")
    join_everything(rita, space_id, channels, hs1.name)
    completed(hs2, [space_id, *channels.values()])

    def say(text: str) -> str:
        status, body = owner.send_text(chat, text)
        assert status == 200, body
        return str(body["event_id"])

    said = [say(f"她还在的时候 {n}") for n in range(25)]
    removed(owner, space_id, channels, rita.user_id)
    removal = owner.state(chat)[(MEMBER, rita.user_id)]["event_id"]
    later = say("她走了以后")
    api = "/_matrix/federation/v1"

    def before(*events: str) -> tuple[str, str, Any]:
        body = {"earliest_events": [], "latest_events": list(events), "limit": 20}
        return "POST", f"{api}/get_missing_events/{q(chat)}", body

    def everything(event_id: str) -> list[tuple[str, str, Any]]:
        return [
            before(event_id),
            ("GET", f"{api}/event/{q(event_id)}", None),
            ("GET", f"{api}/state_ids/{q(chat)}?event_id={q(event_id)}", None),
            ("GET", f"{api}/state/{q(chat)}?event_id={q(event_id)}", None),
            ("GET", f"{api}/event_auth/{q(chat)}/{q(event_id)}", None),
            ("GET", f"{api}/backfill/{q(chat)}?v={q(event_id)}&limit=10", None),
        ]

    now = ("GET", f"{api}/timestamp_to_event/{q(chat)}?ts={now_ms()}&dir=b", None)
    closed = [*everything(later), *everything(said[0]), before(removal, later), now]
    for status, answer in ask_as(hs2, hs1, *closed, *everything(said[-1])):
        assert status == 403, answer

    [(status, answer)] = ask_as(hs2, hs1, before(removal))
    assert status == 200, answer
    sent = [event["origin_server_ts"] for event in answer["events"]]
    removed_at = owner.state(chat)[(MEMBER, rita.user_id)]["origin_server_ts"]
    assert len(sent) == 20 and max(sent) <= removed_at
    texts = [e["content"].get("body") for e in answer["events"] if e["type"] == "m.room.message"]
    assert set(texts) <= {f"她还在的时候 {n}" for n in range(5, 25)}

    # What it may ask for next: these events, and the state of the room at them.
    path = f"{api}/state_ids/{q(chat)}?event_id={q(said[-1])}"
    [(status, answer), (one, _)] = ask_as(
        hs2, hs1, ("GET", path, None), ("GET", f"{api}/event/{q(said[-1])}", None)
    )
    assert (status, one) == (200, 200), answer
    assert not {removal, later} & {*answer["pdu_ids"], *answer["auth_chain_ids"]}
    for status, answer in ask_as(hs2, hs1, *closed):
        assert status == 403, answer
