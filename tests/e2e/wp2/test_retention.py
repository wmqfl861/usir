# SPDX-License-Identifier: AGPL-3.0-only
"""Retention, files, transfer and dissolution across the two development servers, in
compressed time: one retention day is a second (``retention.day_ms``) and the purge
round runs every five seconds. Verification reports 06 and 07.

hs2 keeps chat channel messages for at most 3 days (``community.retention_max_days``),
shorter than the 20 days the community on hs1 states, so the same channel is purged
on hs2 first, and paging back on hs2 must not bring the purged messages back from hs1.
Both keep the space of a dissolved community for 30 days (``community.dissolved_days``).

The module fixture compresses the days on both servers (one restart each) and puts
the defaults back at the end; nothing else should run on the environment meanwhile.
"""

from __future__ import annotations

import time
from collections.abc import Iterable, Iterator
from typing import Any

import pytest

from harness import (
    CHANNELS,
    HS1,
    HS2,
    MEGOLM,
    MEMBER,
    PL,
    ROLES,
    SETTINGS,
    Homeserver,
    User,
    compose,
    devices,
    downloadable,
    invitations,
    new_device,
    now_ms,
    post_file,
    q,
    restart,
    set_tunables,
    sql,
    start,
    tables_with,
    usage,
    wait_for,
    wait_healthy,
)

HS1_DAYS = {
    "retention.day_ms": 1000,
    "retention.interval_s": 5,
    "media.expiry_interval_s": 5,
    "community.dissolved_days": 30,
}
HS2_DAYS = {**HS1_DAYS, "community.retention_max_days": 3}
SETTLE_S = 90
#: A purge round, the question to the other server and the next purge round.
ASK_S = 240
DISSOLVED = "org.usir.community.dissolved"
#: For how many days a room stays that nobody of a server is in any more (retention/left.py).
LEFT_DAYS = 90
#: What Synapse tells its other processes to forget. It clears that by itself after 7 real days.
CLEARED_LATER = {"cache_invalidation_stream_by_instance"}
#: As deep as an event of a room can lie.
MAX_DEPTH = 2**53 - 1


@pytest.fixture(scope="module", autouse=True)
def compressed() -> Iterator[None]:
    set_tunables(HS1, HS1_DAYS)
    set_tunables(HS2, HS2_DAYS)
    try:
        yield
    finally:
        set_tunables(HS1, dict.fromkeys(HS1_DAYS))
        set_tunables(HS2, dict.fromkeys(HS2_DAYS))


def took(what: str, since: float) -> None:
    """A measurement line for the reports: seconds since ``since``."""
    print(f"{what}: {time.monotonic() - since:.1f} s")


def community(stamp: str, **fields: Any) -> tuple[User, str, dict[str, str]]:
    owner = HS1.login(f"keeper{stamp}")
    space_id = owner.create_community(**fields)
    return owner, space_id, owner.channels(space_id)


def join_everything(user: User, space_id: str, channels: dict[str, str]) -> None:
    for room_id in (space_id, *channels.values()):
        status, body = user.join(room_id, HS1.name)
        assert status == 200, body


def join_invited(user: User, room_ids: Iterable[str]) -> None:
    """Join the rooms once the invitations are here, in this order: whoever is in a channel
    but not in the space is taken out of it. The user's server then first hears of the rooms
    through the invitations, and Synapse never notes who created them."""
    rooms = list(room_ids)
    wait_for("the invitations", lambda: invitations(user).issuperset(rooms), SETTLE_S)
    for room_id in rooms:
        status, body = user.join(room_id)
        assert status == 200, body


def send(user: User, room_id: str, text: str) -> str:
    status, body = user.send_text(room_id, text)
    assert status == 200, body
    return str(body["event_id"])


def page_of(user: User, path: str) -> dict[str, Any]:
    """One page, asked for again after a 500: Synapse answers that when a purge deletes
    an event after it read the page (docs/verification/06-retention-and-quota.md)."""
    status, body = user.call("GET", path)
    if status == 500:
        time.sleep(1)
        return dict(user.ok("GET", path))
    assert status == 200, body
    return dict(body)


def bodies(user: User, room_id: str) -> list[str]:
    """Every message the user can page back to, oldest first."""
    found: list[str] = []
    token = ""
    for _ in range(20):
        suffix = f"&from={q(token)}" if token else ""
        path = f"/_matrix/client/v3/rooms/{q(room_id)}/messages?dir=b&limit=100{suffix}"
        page = page_of(user, path)
        found += [
            str(e["content"].get("body"))
            for e in page["chunk"]
            if e["type"] == "m.room.message" and "body" in e.get("content", {})
        ]
        token = page.get("end", "")
        if not page["chunk"] or not token:
            break
    return list(reversed(found))


def held(server: Homeserver, room_ids: Iterable[str]) -> int:
    """How many of the rooms this server has."""
    in_list = ", ".join(f"'{room_id}'" for room_id in room_ids)
    return int(sql(server, f"SELECT count(*) FROM rooms WHERE room_id IN ({in_list})"))


def account_bytes(user: User) -> int:
    return int(user.ok("GET", "/_usir/client/v1/media/usage")["account"]["used_bytes"])


def dissolve(owner: User, space_id: str) -> None:
    status, body = owner.put_state(space_id, DISSOLVED, "", {"v": 1, "dissolved_ts": now_ms()})
    assert status == 200, body


def seen_in_the_space(user: User, space_id: str, since: str) -> tuple[bool, str]:
    """What a phone that was off since ``since`` finds out from the space its user is no
    longer in: whether it was dissolved, and who took the user out."""
    room = user.sync(since)["rooms"]["leave"][space_id]
    events = room["state"]["events"] + room["timeline"]["events"]
    now = {(e["type"], e["state_key"]): e for e in events if "state_key" in e}
    removal = now[(MEMBER, user.user_id)]
    assert removal["content"]["membership"] == "leave"
    return (DISSOLVED, "") in now, str(removal["sender"])


def asks_to_chat(user: User, invited: User) -> str:
    """A private chat as the app creates it (usir_synapse/dm/template.py), which the other has
    not accepted yet."""
    encryption = {"type": "m.room.encryption", "state_key": "", "content": {"algorithm": MEGOLM}}
    marker = {"type": "org.usir.dm", "state_key": "", "content": {"v": 1}}
    body = {
        "invite": [invited.user_id],
        "is_direct": True,
        "initial_state": [encryption, marker],
    }
    return str(user.ok("POST", "/_matrix/client/v3/createRoom", body)["room_id"])


def private_chat(user: User, invited: User) -> str:
    room_id = asks_to_chat(user, invited)
    status, answer = invited.join(room_id, user.server.name)
    assert status == 200, answer
    return room_id


def stored(server: Homeserver, room_id: str, marker: str) -> int:
    """Events of the room that this server stores with the marker in their JSON."""
    return int(
        sql(
            server,
            "SELECT count(*) FROM events e JOIN event_json j ON j.event_id = e.event_id"
            f" WHERE e.room_id = '{room_id}' AND j.json LIKE '%{marker}%'",
        )
    )


def readable(server: Homeserver, room_ids: Iterable[str]) -> set[str]:
    """The messages of the rooms whose content this server has."""
    in_list = ", ".join(f"'{room_id}'" for room_id in room_ids)
    rows = sql(
        server,
        "SELECT e.event_id FROM events e JOIN event_json j ON j.event_id = e.event_id"
        f" WHERE e.room_id IN ({in_list}) AND e.type = 'm.room.message'"
        " AND j.json::json->'content'->>'body' IS NOT NULL",
    )
    return set(rows.split())


def write_on_from(server: Homeserver, room_id: str, depth: str) -> None:
    """The next event that the server writes into the room says that it lies one deeper than
    this, wherever it really does. ``depth`` in the expression is where the last one lies."""
    ends = f"SELECT event_id FROM event_forward_extremities WHERE room_id = '{room_id}'"
    sql(server, f"UPDATE events SET depth = {depth} WHERE event_id IN ({ends})")


# -- verification 06: purging by category, paging back after a purge --------------------


def test_each_server_purges_by_its_range_and_paging_back_brings_nothing_back(
    stamp: str,
) -> None:
    owner, space_id, channels = community(stamp, retention_days=20)
    member = HS2.login(f"reader{stamp}")
    join_everything(member, space_id, channels)
    general, announcements = channels["general"], channels["announcements"]
    marker = f"old{stamp}"
    old_ids = [send(owner, general, f"{marker}-1"), send(owner, general, f"{marker}-2")]
    old_ids.append(send(member, general, f"{marker}-hs2"))  # hs2's own user's message
    send(owner, announcements, f"{marker}-notice")
    wait_for("hs2 to have the messages", lambda: stored(HS2, general, marker) == 3 or None)
    time.sleep(4)
    send(owner, general, f"fresh{stamp}")  # the cut event of the next rounds
    sent = time.monotonic()

    # hs2 keeps the channel for 3 days, hs1 for the community's 20.
    wait_for(
        "hs2 to purge the channel",
        lambda: stored(HS2, general, marker) == 0 or None,
        timeout_s=SETTLE_S,
    )
    took("hs2 purged the 3-day-old messages, after the newest was sent", sent)
    assert stored(HS1, general, marker) == 3
    assert stored(HS2, announcements, marker) == 1  # announcements are not purged by time

    # Paging back on hs2 fetches the history from hs1 again; it must not come back.
    seen = bodies(member, general)
    assert not [text for text in seen if text.startswith(marker)], seen
    refetched = sql(
        HS2,
        "SELECT count(*) FROM event_json WHERE event_id IN ("
        + ", ".join(f"'{event_id}'" for event_id in old_ids)
        + f") AND json NOT LIKE '%{marker}%'",
    )
    print(f"events fetched again by hs2 and stored without their content: {refetched}")
    assert stored(HS2, general, marker) == 0
    assert f"{marker}-notice" in bodies(member, announcements)

    # hs1 purges the same channel once its 20 days are over.
    wait_for(
        "hs1 to purge the channel",
        lambda: stored(HS1, general, marker) == 0 or None,
        timeout_s=SETTLE_S,
    )
    took("hs1 purged them, after the newest was sent", sent)
    assert not [text for text in bodies(owner, general) if text.startswith(marker)]


def test_whatever_depth_a_server_claims_messages_go_in_time_and_none_early(stamp: str) -> None:
    """Synapse purges a room up to a depth, and how deep an event lies says the server that
    wrote it. hs2 does not tell the truth in three private chats, each time in another way;
    all later messages of either server build on that."""
    # As deep as can be; at the beginning; as deep as messages that come due before it.
    claims = (f"{MAX_DEPTH - 1}", "1", "depth - 7")
    alice = HS1.login(f"honest{stamp}")
    chats: dict[str, User] = {}
    for n in range(len(claims)):
        other = HS2.login(f"diver{n}{stamp}")
        chats[private_chat(alice, other)] = other
    sent: dict[str, float] = {}
    last: dict[str, str] = {}
    seen: set[str] = set()
    started = time.monotonic()
    for turn in range(24):
        for claim, (room_id, other) in zip(claims, chats.items(), strict=True):
            if turn % 6 == 5:
                write_on_from(HS2, room_id, claim)
            now = time.monotonic()
            event_id = send(other if turn % 6 == 5 else alice, room_id, f"{turn}")
            sent[event_id] = now
            last[room_id] = event_id
        here = readable(HS1, chats)
        ages = [time.monotonic() - sent[event_id] for event_id in seen - here]
        assert min(ages, default=3) >= 3  # private chats keep their messages for 3 days
        seen |= here
        time.sleep(max(0, started + (turn + 1) / 2 - time.monotonic()))
    written = time.monotonic()
    for server in (HS1, HS2):
        wait_for(
            f"{server.service} to delete all but the last messages",
            lambda s=server: readable(s, chats) == set(last.values()),
            SETTLE_S,
        )
        took(f"{server.service} had only the last messages, after they were sent", written)
    for room_id, other in chats.items():
        assert bodies(alice, room_id) == bodies(other, room_id) == ["23"]


def test_messages_fetched_later_go_in_time_where_no_purge_gets_to_them(stamp: str) -> None:
    """All messages of a channel lie as deep as can be, since a server lied. Then someone of
    hs2 comes into it and looks at what was written before: hs2 fetches that from hs1, and
    cannot go by the order in which it came."""
    set_tunables(HS2, {"community.retention_max_days": 365})
    owner, space_id, channels = community(stamp, retention_days=365)
    general = channels["general"]
    write_on_from(HS1, general, f"{MAX_DEPTH - 1}")
    written = {send(owner, general, f"{n}") for n in range(3)}
    member = HS2.login(f"late{stamp}")
    join_everything(member, space_id, channels)
    assert sorted(bodies(member, general)) == ["0", "1", "2"]
    assert readable(HS2, [general]) == written
    # 3 days again. The first round after a start is one of those that look for them.
    set_tunables(HS2, HS2_DAYS)
    started = time.monotonic()
    wait_for("hs2 to delete them", lambda: not readable(HS2, [general]), SETTLE_S)
    took("hs2 had none of the fetched messages any more, after it started", started)
    assert bodies(member, general) == []
    assert readable(HS1, [general]) == written


# -- verification 06: rooms that nobody of a server is in any more ------------------------


def test_a_private_chat_goes_from_each_server_that_nobody_is_in_it_any_more(stamp: str) -> None:
    """And so does a request that came to nothing, of which the server of who was asked has no
    more than the invitation. After that, no table names the two together."""
    pairs = {
        name: (HS1.login(f"{name}1{stamp}"), HS2.login(f"{name}2{stamp}"))
        for name in ("both", "one", "declined", "withdrawn", "unanswered")
    }
    rooms: dict[str, str] = {}
    for name in ("both", "one"):
        rooms[name] = private_chat(*pairs[name])
        for user in pairs[name]:
            send(user, rooms[name], f"hello from {user.server.name}")
    for name in ("declined", "withdrawn", "unanswered"):
        ours, theirs = pairs[name]
        rooms[name] = asks_to_chat(ours, theirs)
        wait_for("the invitation", lambda n=name, u=theirs: rooms[n] in invitations(u) or None)

    def named(server: Homeserver) -> set[str]:
        """The pairs that the server's database still names together."""
        found = tables_with(server, {n: [u.user_id for u in users] for n, users in pairs.items()})
        return {name for name, tables in found.items() if tables - CLEARED_LATER}

    assert named(HS1) == named(HS2) == set(pairs)

    left = "leave"
    ours, phone = pairs["both"]
    since = str(phone.sync()["next_batch"])  # it is off from now on
    assert ours.leave(rooms["both"])[0] == 200
    wait_for("hs2 to hear it", lambda: phone.membership(rooms["both"], ours.user_id) == left)
    assert phone.leave(rooms["both"])[0] == 200  # not on that phone: he moved to another
    ours, theirs = pairs["one"]
    assert ours.leave(rooms["one"])[0] == 200
    wait_for("hs2 to hear it", lambda: theirs.membership(rooms["one"], ours.user_id) == left)
    ours, theirs = pairs["declined"]
    assert theirs.leave(rooms["declined"])[0] == 200
    wait_for("hs1 to hear it", lambda: ours.membership(rooms["declined"], theirs.user_id) == left)
    assert ours.leave(rooms["declined"])[0] == 200
    ours, theirs = pairs["withdrawn"]
    assert ours.act(rooms["withdrawn"], "kick", theirs.user_id)[0] == 200
    assert ours.leave(rooms["withdrawn"])[0] == 200
    wait_for("hs2 to hear it", lambda: not invitations(theirs) or None)

    # The first round after a start looks for such rooms, and then one a day.
    for server, stay in ((HS1, {"unanswered"}), (HS2, {"one", "unanswered"})):
        gone = [rooms[name] for name in rooms.keys() - stay]
        assert held(server, gone) == len(gone)
        pass_days(server, LEFT_DAYS, gone)
        restart(server)
        started = time.monotonic()
        wait_for(
            f"{server.service} to delete the rooms",
            lambda s=server, r=gone: held(s, r) == 0,
            SETTLE_S,
        )
        took(f"{server.service} deleted the rooms, after it was up", started)
        assert named(server) == stay

    # What the phone goes by that was off all the time.
    assert "leave" not in phone.sync(since).get("rooms", {})
    assert phone.joined_rooms() == set()
    assert phone.leave(rooms["both"])[0] == 404
    # Whoever is still in a room can ask the other one again, also into the same.
    ours, theirs = pairs["one"]
    assert theirs.act(rooms["one"], "invite", ours.user_id)[0] == 200
    join_invited(ours, [rooms["one"]])
    for user, other in ((theirs, ours), (ours, theirs)):
        said = [f"again, from {user.server.service}"]
        send(user, rooms["one"], said[0])
        wait_for("the message", lambda u=other, s=said: bodies(u, rooms["one"])[-1:] == s or None)
    # And a request can still be accepted.
    ours, theirs = pairs["unanswered"]
    status, answer = theirs.join(rooms["unanswered"], HS1.name)
    assert status == 200, answer
    send(theirs, rooms["unanswered"], "yes?")
    wait_for("the answer", lambda: bodies(ours, rooms["unanswered"]) == ["yes?"] or None)


def pass_days(server: Homeserver, days: int, room_ids: Iterable[str]) -> None:
    """What happened in these rooms was so many days earlier, once the server is restarted."""
    rooms = ", ".join(f"'{room_id}'" for room_id in room_ids)
    ago = days * int(HS1_DAYS["retention.day_ms"])
    sql(server, f"UPDATE events SET received_ts = received_ts - {ago} WHERE room_id IN ({rooms})")


# -- verification 06: files ---------------------------------------------------------------


def test_files_of_chat_channels_expire_with_them_on_the_uploaders_server(stamp: str) -> None:
    _, space_id, channels = community(stamp, retention_days=20)
    member = HS2.login(f"poster{stamp}")
    join_everything(member, space_id, channels)
    chat = post_file(member, space_id, channels["general"], "general", b"c" * 1000).mxc
    kept = post_file(member, space_id, channels["files"], "files", b"f" * 2000).mxc
    assert usage(member, space_id) == (3000, 3000)  # counted per community on hs2
    posted = time.monotonic()
    # hs2 keeps the channel's messages for 3 days, so the file goes with them.
    wait_for("the chat file to expire", lambda: not downloadable(member, chat) or None, SETTLE_S)
    took("the chat file was gone on hs2, after it was posted", posted)
    # The file goes first, then its claim: the quota comes back a moment later.
    wait_for("the quota to come back", lambda: usage(member, space_id) == (2000, 2000) or None)
    assert downloadable(member, kept)  # group files do not expire


# -- verification 07: transfer and dissolution --------------------------------------------


def levels(user: User, room_id: str) -> dict[str, int]:
    return {k: int(v) for k, v in (user.content(room_id, PL) or {}).get("users", {}).items()}


def test_after_a_transfer_the_old_owner_has_no_rights_left(stamp: str) -> None:
    owner, space_id, channels = community(stamp)
    heir = HS1.login(f"heir{stamp}")
    member = HS2.login(f"guest{stamp}")
    join_everything(heir, space_id, channels)
    join_everything(member, space_id, channels)
    rooms = (space_id, *channels.values())
    status, body = owner.put_state(space_id, ROLES, "", {"v": 1, "admins": [heir.user_id]})
    assert status == 200, body
    settings = owner.content(space_id, SETTINGS)
    status, body = owner.put_state(space_id, SETTINGS, "", {**settings, "owner": heir.user_id})
    assert status == 200, body
    transferred = time.monotonic()

    def moved() -> bool | None:
        for viewer in (owner, member):  # this server and the other one
            for room_id in rooms:
                users = levels(viewer, room_id)
                if users.get(heir.user_id) != 90 or owner.user_id in users:
                    return None
        return True

    wait_for("the power levels to follow the owner", moved, SETTLE_S)
    took("the power levels of the 4 rooms followed the new owner on both servers", transferred)

    def off_the_list() -> bool:
        return all(viewer.content(space_id, ROLES)["admins"] == [] for viewer in (heir, member))

    # The heir was an admin and would be one again after handing the community on.
    wait_for("the new owner to leave the list of admins", off_the_list, SETTLE_S)
    message = send(member, channels["general"], f"hello{stamp}")
    refused = {
        "settings": owner.put_state(space_id, SETTINGS, "", {**settings, "join_mode": "invite"}),
        "admins": owner.put_state(space_id, ROLES, "", {"v": 1, "admins": [owner.user_id]}),
        "channels": owner.put_state(space_id, CHANNELS, "", owner.content(space_id, CHANNELS)),
        "dissolve": owner.put_state(space_id, DISSOLVED, "", {"v": 1, "dissolved_ts": now_ms()}),
        "kick": owner.act(space_id, "kick", member.user_id),
        "announce": owner.send_text(channels["announcements"], "still the boss?"),
        "redact": owner.redact(channels["general"], message),
    }
    assert {name: status for name, (status, _) in refused.items()} == dict.fromkeys(refused, 403)
    # The new owner can do all of it, and a new channel follows the new owner too.
    new_settings = {**settings, "owner": heir.user_id, "name": f"新主人{stamp}"}
    assert heir.put_state(space_id, SETTINGS, "", new_settings)[0] == 200
    assert heir.put_state(space_id, ROLES, "", {"v": 1, "admins": [member.user_id]})[0] == 200
    listing = heir.content(space_id, CHANNELS)
    listing["channels"].append({"key": "events", "name": "活动", "kind": "chat", "order": 3})
    assert heir.put_state(space_id, CHANNELS, "", listing)[0] == 200
    events = heir.channels(space_id, count=4, timeout_s=SETTLE_S)["events"]
    wait_for("the heir in the new channel", lambda: events in heir.joined_rooms() or None, SETTLE_S)
    assert levels(heir, events).get(heir.user_id) == 90
    assert owner.user_id not in levels(heir, events)
    assert heir.send_text(channels["announcements"], "new management")[0] == 200
    assert heir.redact(channels["general"], message)[0] == 200
    assert heir.act(space_id, "kick", owner.user_id)[0] == 200
    status, body = heir.put_state(space_id, DISSOLVED, "", {"v": 1, "dissolved_ts": now_ms()})
    assert status == 200, body


def test_dissolving_removes_everyone_and_the_other_server_drops_its_copies(stamp: str) -> None:
    """The channels and the files go at once, the space much later: a phone that was off
    meanwhile learns from it that the community is over."""
    owner, space_id, channels = community(stamp)
    member = HS2.login(f"leaver{stamp}")
    assert member.join(space_id, HS1.name)[0] == 200
    join_invited(member, channels.values())
    known = [{new_device(user)} for user in (owner, member)]
    assert [devices(member, owner), devices(owner, member)] == known
    mxc = post_file(member, space_id, channels["files"], "files", b"d" * 500).mxc
    send(owner, channels["announcements"], f"notice{stamp}")
    rooms = list(channels.values())
    wait_for("hs2 to hold its copies", lambda: held(HS2, [space_id, *rooms]) == 4 or None)
    phones = [(user, str(user.sync()["next_batch"])) for user in (owner, member)]
    dissolve(owner, space_id)
    dissolved = time.monotonic()
    wait_for("hs1 to delete the channels", lambda: held(HS1, rooms) == 0 or None, SETTLE_S)
    took("hs1 deleted the 3 channels, after the dissolution", dissolved)
    wait_for("hs2 to delete its copies", lambda: held(HS2, rooms) == 0 or None, SETTLE_S)
    took("hs2 deleted its copies of the 3 channels, after the dissolution", dissolved)
    assert not (member.joined_rooms() & {space_id, *rooms})
    wait_for("hs2 to free the file", lambda: not downloadable(member, mxc) or None, SETTLE_S)
    took("hs2 deleted the group file, after the dissolution", dissolved)
    wait_for("hs2 to give the quota back", lambda: account_bytes(member) == 0 or None)
    for user, since in phones:
        assert seen_in_the_space(user, space_id, since) == (True, f"@usir-service:{HS1.name}")
    status, body = member.join(space_id, HS1.name)  # it was open to everyone
    assert status == 403, body
    for server in (HS1, HS2):
        gone = f"{server.service} to delete the space"
        wait_for(gone, lambda s=server: held(s, [space_id]) == 0 or None, SETTLE_S)
        took(f"{server.service} deleted the space, after the dissolution", dissolved)

    # From now on neither server hears of new devices of the other's users. When two of
    # them meet again, it must not go by the devices it knew.
    for user, names in ((owner, known[0]), (member, known[1])):
        names.add(new_device(user.server.login(user.user_id[1:].partition(":")[0])))
    private_chat(member, owner)
    assert [devices(member, owner), devices(owner, member)] == known


def test_removed_channels_go_on_both_servers_and_the_others_stay(stamp: str) -> None:
    """The user of hs2 is in one of the two channels and never took the invitation to the
    other: hs2 does not know what kind of room that is, so hs1 has to take it back."""
    owner, space_id, channels = community(stamp)
    member = HS2.login(f"player{stamp}")
    join_everything(member, space_id, channels)
    before = owner.content(space_id, CHANNELS)
    more = [
        {"key": key, "name": key, "kind": "chat", "order": 3 + n}
        for n, key in enumerate(("games", "music"))
    ]
    listing = {**before, "channels": [*before["channels"], *more]}
    assert owner.put_state(space_id, CHANNELS, "", listing)[0] == 200
    known = owner.channels(space_id, count=5, timeout_s=SETTLE_S)
    games, music = known["games"], known["music"]
    join_invited(member, [games])
    wait_for("the invitation", lambda: music in invitations(member) or None, SETTLE_S)
    wait_for("the owner in the channel", lambda: games in owner.joined_rooms() or None)
    mxc = post_file(owner, space_id, games, "games", b"g" * 700).mxc
    wait_for("hs2 to have the message", lambda: "file.bin" in bodies(member, games) or None)

    assert owner.put_state(space_id, CHANNELS, "", before)[0] == 200
    removed = time.monotonic()
    for user in (owner, member):
        silent = f"{user.server.service} to take no more messages"
        wait_for(silent, lambda u=user: u.send_text(games, "?")[0] == 403 or None, SETTLE_S)
        took(f"{user.server.service} took no more messages, after the removal", removed)
    wait_for("hs1 to delete the channels", lambda: held(HS1, [games, music]) == 0, SETTLE_S)
    took("hs1 deleted the 2 channels, after the removal", removed)
    wait_for("hs2 to delete its copy", lambda: held(HS2, [games]) == 0, SETTLE_S)
    took("hs2 deleted its copy, after the removal", removed)
    wait_for("the invitation to go", lambda: music not in invitations(member), SETTLE_S)
    # Long before its 90 days are over.
    wait_for("hs1 to free the file", lambda: not downloadable(owner, mxc), SETTLE_S)
    took("hs1 deleted the file, after the removal", removed)
    wait_for("hs1 to give the quota back", lambda: account_bytes(owner) == 0)
    assert member.joined_rooms() == {space_id, *channels.values()}
    message = f"still here{stamp}"
    send(member, channels["general"], message)
    wait_for("the message on hs1", lambda: message in bodies(owner, channels["general"]))


def test_a_server_that_missed_the_dissolution_drops_its_copies_after_asking(stamp: str) -> None:
    """Two communities on hs1 that hs2 cannot hear the end of: hs2 is down while they
    are dissolved, and the only user of hs2 in the second one, which takes people by
    invitation, had left it before. hs1 is restarted meanwhile and no longer knows what it was
    going to send."""
    owner, space_id, channels = community(stamp)
    member = HS2.login(f"away{stamp}")
    join_everything(member, space_id, channels)
    second_id = owner.create_community(join_mode="invite")
    second = owner.channels(second_id)
    former = HS2.login(f"former{stamp}")
    for room_id in (second_id, *second.values()):
        assert owner.act(room_id, "invite", former.user_id)[0] == 200
    join_invited(former, (second_id, *second.values()))
    files = [
        post_file(member, space_id, channels["files"], "files", b"a" * 500).mxc,
        post_file(former, second_id, second["files"], "files", b"b" * 500).mxc,
    ]
    rooms = [*channels.values(), *second.values()]
    everything = [space_id, second_id, *rooms]
    spaces = f"'{space_id}', '{second_id}'"
    noted = f"SELECT count(*) FROM usir_retention_copies WHERE space_id IN ({spaces})"
    wait_for("hs2 to write its copies down", lambda: sql(HS2, noted) == "8" or None, SETTLE_S)
    assert former.leave(second_id)[0] == 200
    wait_for("the user to be out of it", lambda: not (former.joined_rooms() & set(rooms)) or None)
    since = str(member.sync()["next_batch"])

    compose("stop", HS2.service)
    try:
        dissolve(owner, space_id)
        dissolve(owner, second_id)
        wait_for("hs1 to delete the channels", lambda: held(HS1, rooms) == 0 or None, SETTLE_S)
        compose("stop", HS1.service)
        # Else it sends the last event of each space, and that can be there before hs2 asks.
        sql(HS1, f"DELETE FROM destination_rooms WHERE room_id IN ({spaces})")
        compose("start", HS1.service)
        wait_healthy(HS1)
    finally:
        start(HS2)
    back = time.monotonic()
    assert held(HS2, everything) == 8
    wait_for("hs2 to delete its copies", lambda: held(HS2, rooms) == 0 or None, ASK_S)
    took("hs2 deleted its copies of the 6 channels, after it was back", back)
    assert not (member.joined_rooms() & set(everything))
    for user, mxc in zip((member, former), files, strict=True):
        wait_for("hs2 to free the file", lambda u=user, m=mxc: not downloadable(u, m) or None)
        wait_for("hs2 to give the quota back", lambda u=user: account_bytes(u) == 0 or None)
    # hs2 has no marker to show, but its user is out of the community.
    wait_for("the user to be out of the space", lambda: not member.joined_rooms() or None)
    assert seen_in_the_space(member, space_id, since) == (False, member.user_id)
    wait_for("hs2 to delete the spaces", lambda: held(HS2, everything) == 0 or None, SETTLE_S)
    took("hs2 deleted its copies of the 2 spaces, after it was back", back)


# -- verification 06: a server that was offline for longer than it keeps messages --------


def test_a_message_that_arrives_too_late_does_not_keep_the_ones_before_it(stamp: str) -> None:
    """hs2 is down for longer than it keeps the channel's messages. The one it missed has
    expired when it arrives, and nobody says anything after it: hs2 purges what came before
    it all the same. The last test here, because it leaves hs2 with a longer interval."""
    owner, space_id, channels = community(stamp, retention_days=20)
    member = HS2.login(f"quiet{stamp}")
    join_everything(member, space_id, channels)
    general = channels["general"]
    marker = f"before{stamp}"
    for n in range(3):
        send(owner, general, f"{marker}-{n}")
    wait_for("hs2 to have the messages", lambda: stored(HS2, general, marker) == 3 or None)

    compose("stop", HS2.service)
    try:
        late = send(owner, general, f"late{stamp}")
        time.sleep(4)
        # The first round after the start: once the message is there, for which hs1 may take
        # 25 seconds (``harness.wait_for_deliveries``).
        interval = "UPDATE usir_common_tunables SET value = '30'"
        sql(HS2, f"{interval} WHERE name = 'retention.interval_s'")
    finally:
        start(HS2)
    arrived = f"SELECT count(*) FROM events WHERE event_id = '{late}'"
    wait_for("hs2 to get the message it missed", lambda: sql(HS2, arrived) == "1")
    assert stored(HS2, general, f"late{stamp}") == 0  # not what it says
    assert stored(HS2, general, marker) == 3
    wait_for("hs2 to purge the ones before", lambda: stored(HS2, general, marker) == 1, SETTLE_S)
