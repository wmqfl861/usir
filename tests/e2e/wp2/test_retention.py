# SPDX-License-Identifier: AGPL-3.0-only
"""Retention, files, transfer and dissolution across the two development servers, in
compressed time: one retention day is a second (``retention.day_ms``) and the purge
round runs every five seconds. Verification reports 06 and 07.

hs2 keeps chat channel messages for at most 3 days (``community.retention_max_days``),
shorter than the 20 days the community on hs1 states, so the same channel is purged
on hs2 first, and paging back on hs2 must not bring the purged messages back from hs1.

The module fixture compresses the days on both servers (one restart each) and puts
the defaults back at the end; nothing else should run on the environment meanwhile.
"""

from __future__ import annotations

import time
import urllib.error
import urllib.request
from collections.abc import Iterator
from typing import Any

import pytest

from harness import (
    CHANNELS,
    HS1,
    HS2,
    PL,
    ROLES,
    SETTINGS,
    Homeserver,
    User,
    now_ms,
    q,
    set_tunables,
    sql,
    wait_for,
)

HS1_DAYS = {"retention.day_ms": 1000, "retention.interval_s": 5, "media.expiry_interval_s": 5}
HS2_DAYS = {**HS1_DAYS, "community.retention_max_days": 3}
SETTLE_S = 90
DISSOLVED = "org.usir.community.dissolved"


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


def send(user: User, room_id: str, text: str) -> str:
    status, body = user.send_text(room_id, text)
    assert status == 200, body
    return str(body["event_id"])


def bodies(user: User, room_id: str) -> list[str]:
    """Every message the user can page back to, oldest first."""
    found: list[str] = []
    token = ""
    for _ in range(20):
        suffix = f"&from={q(token)}" if token else ""
        path = f"/_matrix/client/v3/rooms/{q(room_id)}/messages?dir=b&limit=100{suffix}"
        page = user.ok("GET", path)
        found += [
            str(e["content"].get("body"))
            for e in page["chunk"]
            if e["type"] == "m.room.message" and "body" in e.get("content", {})
        ]
        token = page.get("end", "")
        if not page["chunk"] or not token:
            break
    return list(reversed(found))


def stored(server: Homeserver, room_id: str, marker: str) -> int:
    """Events of the room that this server stores with the marker in their JSON."""
    return int(
        sql(
            server,
            "SELECT count(*) FROM events e JOIN event_json j ON j.event_id = e.event_id"
            f" WHERE e.room_id = '{room_id}' AND j.json LIKE '%{marker}%'",
        )
    )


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


# -- verification 06: files ---------------------------------------------------------------


def media_call(user: User, method: str, path: str, data: bytes | None = None) -> tuple[int, bytes]:
    headers = {"Authorization": f"Bearer {user.token}"}
    if data is not None:
        headers["Content-Type"] = "application/octet-stream"
    request = urllib.request.Request(  # noqa: S310 - always http://127.0.0.1
        user.server.base + path, data=data, method=method, headers=headers
    )
    try:
        with urllib.request.urlopen(request, timeout=60) as response:  # noqa: S310
            return response.status, response.read()
    except urllib.error.HTTPError as e:
        return e.code, e.read()


def post_file(user: User, space_id: str, room_id: str, key: str, data: bytes) -> str:
    """Reserve, declare, upload, send and confirm a file; returns its address."""
    mxc = str(user.ok("POST", "/_matrix/media/v1/create", {})["content_uri"])
    claim = user.ok(
        "POST",
        "/_usir/client/v1/media/declare",
        {
            "v": 1,
            "mxc_uri": mxc,
            "kind": "community",
            "community": {"space_id": space_id},
            "channel_key": key,
            "size": len(data),
        },
    )
    media_id = mxc.rsplit("/", 1)[1]
    path = f"/_matrix/media/v3/upload/{user.server.name}/{q(media_id)}"
    status, answer = media_call(user, "PUT", path, data)
    assert status == 200, answer
    user._txn += 1
    sent = user.ok(
        "PUT",
        f"/_matrix/client/v3/rooms/{q(room_id)}/send/m.room.message/f{time.monotonic_ns()}",
        {"msgtype": "m.file", "body": "file.bin", "url": mxc},
    )
    body = {"v": 1, "claim_id": claim["claim_id"], "room_id": room_id, **sent}
    user.ok("POST", "/_usir/client/v1/media/confirm", body)
    return mxc


def downloadable(user: User, mxc: str) -> bool:
    server_name, media_id = mxc.removeprefix("mxc://").split("/", 1)
    path = f"/_matrix/client/v1/media/download/{server_name}/{q(media_id)}"
    return media_call(user, "GET", path)[0] == 200


def usage(user: User, space_id: str) -> tuple[int, int]:
    answer = user.ok("GET", f"/_usir/client/v1/media/usage?space_id={q(space_id)}")
    return answer["account"]["used_bytes"], answer["community"]["used_bytes"]


def test_files_of_chat_channels_expire_with_them_on_the_uploaders_server(stamp: str) -> None:
    _, space_id, channels = community(stamp, retention_days=20)
    member = HS2.login(f"poster{stamp}")
    join_everything(member, space_id, channels)
    chat = post_file(member, space_id, channels["general"], "general", b"c" * 1000)
    kept = post_file(member, space_id, channels["files"], "files", b"f" * 2000)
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
    message = send(member, channels["general"], f"hello{stamp}")
    refused = {
        "settings": owner.put_state(space_id, SETTINGS, "", {**settings, "join_mode": "invite"}),
        "admins": owner.put_state(space_id, ROLES, "", {"v": 1, "admins": [owner.user_id]}),
        "channels": owner.put_state(space_id, CHANNELS, "", owner.content(space_id, CHANNELS)),
        "dissolve": owner.put_state(space_id, DISSOLVED, "", {"v": 1, "dissolved_ts": now_ms()}),
        "kick": owner.act(space_id, "kick", member.user_id),
        "announce": owner.send_text(channels["announcements"], "still the boss?"),
        "redact": owner.call(
            "PUT",
            f"/_matrix/client/v3/rooms/{q(channels['general'])}/redact/{q(message)}/r{stamp}",
            {},
        ),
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
    path = f"/_matrix/client/v3/rooms/{q(channels['general'])}/redact/{q(message)}/r{stamp}"
    assert heir.call("PUT", path, {})[0] == 200
    assert heir.act(space_id, "kick", owner.user_id)[0] == 200
    status, body = heir.put_state(space_id, DISSOLVED, "", {"v": 1, "dissolved_ts": now_ms()})
    assert status == 200, body


def test_dissolving_removes_everyone_and_the_other_server_drops_its_copies(stamp: str) -> None:
    owner, space_id, channels = community(stamp)
    member = HS2.login(f"leaver{stamp}")
    join_everything(member, space_id, channels)
    mxc = post_file(member, space_id, channels["files"], "files", b"d" * 500)
    send(owner, channels["announcements"], f"notice{stamp}")
    rooms = (space_id, *channels.values())
    in_list = ", ".join(f"'{room_id}'" for room_id in rooms)
    wait_for(
        "hs2 to hold its copies",
        lambda: sql(HS2, f"SELECT count(*) FROM rooms WHERE room_id IN ({in_list})") == "4" or None,
    )
    status, body = owner.put_state(space_id, DISSOLVED, "", {"v": 1, "dissolved_ts": now_ms()})
    assert status == 200, body
    dissolved = time.monotonic()

    def gone(server: Homeserver) -> bool | None:
        count = sql(server, f"SELECT count(*) FROM rooms WHERE room_id IN ({in_list})")
        return count == "0" or None

    wait_for("hs1 to delete the rooms", lambda: gone(HS1), SETTLE_S)
    took("hs1 deleted the 4 rooms, after the dissolution", dissolved)
    wait_for("hs2 to delete its copies", lambda: gone(HS2), SETTLE_S)
    took("hs2 deleted its 4 copies, after the dissolution", dissolved)
    assert not (member.joined_rooms() & set(rooms))
    wait_for("hs2 to free the file", lambda: not downloadable(member, mxc) or None, SETTLE_S)
    took("hs2 deleted the group file, after the dissolution", dissolved)

    def account_bytes() -> int:
        return int(member.ok("GET", "/_usir/client/v1/media/usage")["account"]["used_bytes"])

    wait_for("hs2 to give the quota back", lambda: account_bytes() == 0 or None)
