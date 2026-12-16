# SPDX-License-Identifier: AGPL-3.0-only
"""Copies of other servers' community rooms: what the remote classifier tells apart."""

from __future__ import annotations

from wp2_fakes import Server, start_server

from usir_synapse.common.rooms import NOT_OURS, RoomClass, RoomKind
from usir_synapse.common.testing import resolve
from usir_synapse.community import events as ev
from usir_synapse.community.remote import KNOWN_MS, UNKNOWN_MS

HS1 = "hs1.usir.test"
HS2 = "hs2.usir.test"
CAT = f"@cat:{HS2}"


def copied() -> tuple[Server, Server, str, dict[str, str]]:
    hs1 = start_server(HS1)
    space = hs1.create_community("ann")
    channels = {
        resolve(hs1.module.ctx.rooms.classify(room_id)).channel_key or "": room_id
        for room_id, s in hs1.community.reconciler.channel_spaces.items()
        if s == space
    }
    hs2 = start_server(HS2)
    hs2.api.copy_rooms(hs1.api, [space, *channels.values()])
    for room_id in [space, *channels.values()]:
        hs2.api.join_copy(CAT, room_id)
    return hs1, hs2, space, channels


def classify(server: Server, room_id: str, *, remote: bool = True) -> RoomClass:
    return resolve(server.module.ctx.rooms.classify(room_id, remote=remote))


def test_copies_are_known_by_their_kind_only_when_asked_for() -> None:
    _, hs2, space, channels = copied()
    assert classify(hs2, space) == RoomClass(RoomKind.SPACE, space_id=space)
    assert classify(hs2, channels["general"]) == RoomClass(
        RoomKind.CHAT, space_id=space, channel_key="general"
    )
    assert classify(hs2, channels["announcements"]).kind is RoomKind.ANNOUNCEMENT
    assert classify(hs2, channels["files"]).kind is RoomKind.FILES
    # Plain classify knows this server's own communities only (closing, listing).
    assert classify(hs2, space, remote=False) == NOT_OURS
    assert classify(hs2, channels["general"], remote=False) == NOT_OURS


def test_only_what_the_communitys_server_wrote_counts() -> None:
    hs1, hs2, space, channels = copied()
    general = hs2.api.room(channels["general"])
    # A member's marker, or a malformed one, does not make a channel.
    marker = general.state[(ev.CHANNEL, "")]
    marker.sender = CAT
    hs2.community.remote.forget(channels["general"])
    assert classify(hs2, channels["general"]) == NOT_OURS
    marker.sender = general.creator
    marker.content = {"v": 1, "kind": "lobby"}
    hs2.community.remote.forget(channels["general"])
    assert classify(hs2, channels["general"]) == NOT_OURS
    # A space without the community settings is not a community.
    del hs2.api.room(space).state[(ev.SETTINGS, "")]
    hs2.community.remote.forget(space)
    assert classify(hs2, space) == NOT_OURS
    # This server's own rooms are never answered as copies.
    own = hs1.create_community("bob")
    assert resolve(hs1.community.remote.classify(own)) is None


def test_answers_are_kept_a_while() -> None:
    _, hs2, space, channels = copied()
    assert classify(hs2, space).kind is RoomKind.SPACE
    hs2.api.rooms.pop(space)  # the copy is deleted
    assert classify(hs2, space).kind is RoomKind.SPACE
    hs2.api.clock.advance(KNOWN_MS)
    assert classify(hs2, space) == NOT_OURS
    unknown = "!later-hs1"
    assert classify(hs2, unknown) == NOT_OURS
    hs2.api.rooms[unknown] = hs2.api.rooms.pop(channels["general"])
    hs2.api.rooms[unknown].room_id = unknown
    assert classify(hs2, unknown) == NOT_OURS
    hs2.api.clock.advance(UNKNOWN_MS)
    assert classify(hs2, unknown).kind is RoomKind.CHAT
