# SPDX-License-Identifier: AGPL-3.0-only
"""Deleting group files across the two development servers (acceptance criterion 11).

A file is kept by the server of the member who posted it, and counts on the quotas there.
Whoever deletes its message, that server then deletes the file and gives the quota back:
an owner or admin has no account on the member's server and cannot ask it to.
"""

from __future__ import annotations

import pytest

from harness import (
    ROLES,
    Homeserver,
    User,
    downloadable,
    post_file,
    q,
    usage,
    wait_for,
)

SETTLE_S = 60


def join_everything(user: User, owner: User, space_id: str, channels: dict[str, str]) -> None:
    status, body = user.join(space_id, owner.server.name)
    assert status == 200, body

    def known() -> bool | None:  # the community's server lets only its members in
        return True if owner.membership(space_id, user.user_id) == "join" else None

    wait_for("the member on the community's server", known, SETTLE_S)
    for room_id in channels.values():
        status, body = user.join(room_id, owner.server.name)
        assert status == 200, body


def may_delete(user: User, room_id: str) -> bool | None:
    """The power levels that make the user an admin reached the user's server."""
    levels = user.content(room_id, "m.room.power_levels") or {}
    return True if levels.get("users", {}).get(user.user_id, 0) >= 50 else None


def has(user: User, room_id: str, event_id: str) -> bool | None:
    path = f"/_matrix/client/v3/rooms/{q(room_id)}/event/{q(event_id)}"
    return True if user.call("GET", path)[0] == 200 else None


@pytest.mark.parametrize("kept_on", ["the other server", "the community's server"])
def test_an_admin_deletes_a_group_file_that_another_server_keeps(
    hs1: Homeserver, hs2: Homeserver, stamp: str, kept_on: str
) -> None:
    """The owner on hs1 deletes a file of hs2's member, an admin on hs2 one of hs1's."""
    owner = hs1.login(f"owner{stamp}")
    space_id = owner.create_community()
    channels = owner.channels(space_id)
    files = channels["files"]
    guest, onlooker = hs2.login(f"guest{stamp}"), hs2.login(f"onlooker{stamp}")
    for member in (guest, onlooker):
        join_everything(member, owner, space_id, channels)
    if kept_on == "the other server":
        poster, deleter = guest, owner
    else:
        poster, deleter = owner, guest
        roles = {"v": 1, "admins": [guest.user_id]}
        assert owner.put_state(space_id, ROLES, "", roles)[0] == 200
        wait_for("the admin's level", lambda: may_delete(guest, files), SETTLE_S)

    kept = post_file(poster, space_id, files, "files", b"k" * 700)
    gone = post_file(poster, space_id, files, "files", b"g" * 300)
    assert usage(poster, space_id) == (1000, 1000)
    for viewer in (deleter, onlooker):
        wait_for("the message there", lambda v=viewer: has(v, files, gone.event_id), SETTLE_S)
    status, body = onlooker.redact(files, gone.event_id)
    assert status == 403, body
    assert downloadable(poster, gone.mxc)

    status, body = deleter.redact(files, gone.event_id)
    assert status == 200, body
    wait_for("the file to go", lambda: not downloadable(poster, gone.mxc) or None, SETTLE_S)
    # The file goes first, then its claim: the quota comes back a moment later.
    wait_for("the quota to come back", lambda: usage(poster, space_id) == (700, 700) or None)
    assert downloadable(poster, kept.mxc)
