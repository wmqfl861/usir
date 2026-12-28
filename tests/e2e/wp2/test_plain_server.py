# SPDX-License-Identifier: AGPL-3.0-only
"""People on any other Matrix server take part in a community, as the protocol document says.

hs3 is a Matrix server without the U社 module, with which hs1's operator lets hs1 deal. Its
users come into communities on hs1 by Matrix requests alone, each one as in
docs/protocol/wp2-communities.md, and their server does what the state of the rooms says.
"""

from __future__ import annotations

import secrets
from collections.abc import Iterator

import pytest

from harness import (
    HS1,
    MEMBER,
    MUTE,
    SETTINGS,
    Homeserver,
    User,
    compose,
    now_ms,
    q,
    set_tunable,
    wait_for,
)

ANY_SERVER = "governance.interoperate_with_all_servers"
CLOSED = "org.usir.community.application_closed"
DISSOLVED = "org.usir.community.dissolved"
REASON = "名额已满"


@pytest.fixture(scope="module")
def hs3() -> Iterator[Homeserver]:
    profile = ("--profile", "hs3")
    third = ("hs3-ingress", "hs3")
    ran = "hs3" in compose(*profile, "ps", "--services", "--status", "running").stdout.split()
    compose(*profile, "up", "-d", "--wait", "--pull", "never", "--no-deps", *third)
    # Restarts hs1 as well, which may have noted that there is no hs3.
    set_tunable(HS1, ANY_SERVER, True)
    try:
        yield Homeserver("hs3.usir.test", "http://127.0.0.1:8010", "hs3", "")
    finally:
        set_tunable(HS1, ANY_SERVER, None)
        if not ran:
            compose(*profile, "stop", *third)


class Phone:
    """Somebody on hs3, and what the syncs of their phone brought."""

    def __init__(self, server: Homeserver, localpart: str) -> None:
        account = {
            "username": localpart,
            "password": secrets.token_urlsafe(24),
            "auth": {"type": "m.login.dummy"},
        }
        status, session = server.request("POST", "/_matrix/client/v3/register", account)
        assert status == 200
        self.user = User(server, session["user_id"], session["access_token"])
        self._since: str | None = None
        self.invited: set[str] = set()
        self.left: set[str] = set()
        #: The types of the events in each room.
        self.events: dict[str, set[str]] = {}
        #: How applications ended: the space, the outcome, the reason.
        self.closed: list[tuple[str, str, str | None]] = []

    def sync(self) -> Phone:
        answer = self.user.sync(self._since)
        self._since = answer["next_batch"]
        rooms = answer.get("rooms", {})
        self.invited |= set(rooms.get("invite", {}))
        self.left |= set(rooms.get("leave", {}))
        for room_id, room in [*rooms.get("join", {}).items(), *rooms.get("leave", {}).items()]:
            events = [*room["timeline"]["events"], *room.get("state", {}).get("events", [])]
            self.events.setdefault(room_id, set()).update(event["type"] for event in events)
        for message in answer.get("to_device", {}).get("events", []):
            if message["type"] == CLOSED:
                said = message["content"]
                assert said["community"]["server_name"] == HS1.name
                end = (said["community"]["space_id"], said["outcome"], said.get("reason"))
                self.closed.append(end)
        return self


def preview(space_id: str) -> tuple[int, dict]:
    """What hs1 tells whoever has the link."""
    return HS1.request("GET", f"/_usir/public/v1/join_info/{q(space_id)}")


def enter_channels(phone: Phone, channels: dict[str, str]) -> None:
    """Accepts the invitation to each channel."""
    for room_id in channels.values():
        wait_for("the invitation", lambda room_id=room_id: room_id in phone.sync().invited)
        assert phone.user.join(room_id, HS1.name)[0] == 200


def is_heard(phone: Phone, owner: User, room_id: str) -> None:
    text = f"greetings from {phone.user.server.name}"
    assert phone.user.send_text(room_id, text)[0] == 200
    messages = f"/_matrix/client/v3/rooms/{q(room_id)}/messages?dir=b&limit=10"
    wait_for("the message", lambda: text in str(owner.ok("GET", messages)))


def test_they_apply_and_are_members_like_others(hs3: Homeserver, stamp: str) -> None:
    owner = HS1.login(f"owner{stamp}")
    space_id = owner.create_community(join_mode="approval")
    channels = owner.channels(space_id)
    ann = Phone(hs3, f"ann{stamp}")

    def applies(phone: Phone, answer: str) -> None:
        assert phone.user.knock(space_id, HS1.name, answer)[0] == 200

        def arrived() -> bool:
            member = owner.content(space_id, MEMBER, phone.user.user_id) or {}
            return (member.get("membership"), member.get("reason")) == ("knock", answer)

        wait_for("the application", arrived)

    def is_told(phone: Phone, action: str, outcome: str) -> None:
        path = f"/_matrix/client/v3/rooms/{q(space_id)}/{action}"
        owner.ok("POST", path, {"user_id": phone.user.user_id, "reason": REASON})
        wait_for("the notice", lambda: (space_id, outcome, REASON) in phone.sync().closed)

    def waiting() -> dict[str, set[str]]:
        listed = owner.status(space_id).get("pending_invites", [])
        return {one["user_id"]: set(one["channels"]) for one in listed}

    # Turned down. As nobody of hs3 is in the space, hs3 learns that from the app.
    status, info = preview(space_id)
    assert (status, info["join_mode"]) == (200, "approval")
    applies(ann, "朋友带我来的")
    is_told(ann, "kick", "refused")
    assert ann.user.leave(space_id)[0] == 200

    # Approved, and invited into the channels by an admin's app.
    applies(ann, "再试一次")
    assert owner.act(space_id, "invite", ann.user.user_id)[0] == 200
    wait_for("the invitation", lambda: space_id in ann.sync().invited)
    assert ann.user.join(space_id, HS1.name)[0] == 200
    wait_for("ann to be listed", lambda: waiting() == {ann.user.user_id: set(channels)})
    for room_id in channels.values():
        assert owner.act(room_id, "invite", ann.user.user_id)[0] == 200
    enter_channels(ann, channels)
    wait_for("nobody to be listed", lambda: waiting() == {})
    is_heard(ann, owner, channels["general"])

    # Her own server knows what she may do.
    assert ann.user.send_text(channels["announcements"], "a word to all")[0] == 403
    assert ann.user.put_state(space_id, SETTINGS, "", {"v": 1})[0] == 403
    until = {"v": 1, "until_ts": now_ms() + 3_600_000}
    for mute, expected in ((until, 403), ({}, 200)):
        assert owner.put_state(space_id, MUTE, ann.user.state_key, mute)[0] == 200
        wait_for(
            f"her messages to get {expected}",
            lambda expected=expected: (
                ann.user.send_text(channels["general"], "still here?")[0] == expected
            ),
        )

    # Now hs3 hears by itself how an application ends: the app has nothing left to do.
    ben = Phone(hs3, f"ben{stamp}")
    for action, outcome in (("kick", "refused"), ("ban", "banned")):
        applies(ben, f"to be {outcome}")
        ben.sync().left.clear()
        is_told(ben, action, outcome)
        wait_for("hs3 to hear of it", lambda: space_id in ben.sync().left)
        assert ben.user.leave(space_id)[0] == 403
    assert ben.user.knock(space_id, HS1.name)[0] == 403

    # Whoever leaves the space is out of everything.
    assert ann.user.leave(space_id)[0] == 200
    wait_for("ann to be out", lambda: ann.sync().left >= {space_id, *channels.values()})
    for room_id in channels.values():
        wait_for(
            "hs1 to see it",
            lambda room_id=room_id: owner.membership(room_id, ann.user.user_id) == "leave",
        )


def test_they_join_an_open_community_and_see_it_end(hs3: Homeserver, stamp: str) -> None:
    owner = HS1.login(f"owner{stamp}")
    space_id = owner.create_community()
    channels = owner.channels(space_id)
    cleo = Phone(hs3, f"cleo{stamp}")
    assert cleo.user.join(space_id, HS1.name)[0] == 200
    enter_channels(cleo, channels)
    is_heard(cleo, owner, channels["general"])
    cleo.sync()
    end = {"v": 1, "dissolved_ts": now_ms()}
    assert owner.put_state(space_id, DISSOLVED, "", end)[0] == 200
    wait_for("cleo to be out", lambda: space_id in cleo.sync().left)
    assert DISSOLVED in cleo.events[space_id]
    assert cleo.user.send_text(channels["general"], "still here?")[0] == 403
    status, info = preview(space_id)
    assert (status, info["errcode"]) == (410, "USIR_COMMUNITY_DISSOLVED")
