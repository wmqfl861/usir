# SPDX-License-Identifier: AGPL-3.0-only
"""A community that the operator is closing: frozen for some days, in which nobody can do
anything in it and the operator can take the closing back, then dissolved."""

from __future__ import annotations

from typing import Any

import pytest
from synapse.module_api.errors import SynapseError
from test_reconciler import OWNER, can_write, channels, member_join, settings, write
from wp2_fakes import MEMBER, SERVICE, Server, start_server

from usir_synapse.common.testing import resolve
from usir_synapse.community import events as ev
from usir_synapse.community import plan

DAY_MS = 86_400_000
FAR = "@far:hs2.usir.test"


def freeze(server: Server, space_id: str, dissolves_ts: int | None = None) -> int:
    dissolves_ts = dissolves_ts or server.api.clock.now_ms + 7 * DAY_MS
    resolve(server.module.ctx.hooks.freeze_community(space_id, dissolves_ts))
    return dissolves_ts


def unfreeze(server: Server, space_id: str) -> None:
    resolve(server.module.ctx.hooks.unfreeze_community(space_id))


def rooms_of(server: Server, space_id: str) -> list[str]:
    return [space_id, *channels(server, space_id).values()]


def rights(server: Server, space_id: str) -> dict[tuple[str, str], Any]:
    """Who may do what in every room of the community, and who may come in."""
    shown = {}
    for room_id in rooms_of(server, space_id):
        for event_type in (plan.PL, plan.JOIN_RULES):
            content = dict(server.api.room(room_id).content(event_type) or {})
            content.pop(ev.CAUSE_FIELD, None)
            shown[(room_id, event_type)] = content
    return shown


def refused(call: Any, *args: Any) -> Any:
    with pytest.raises(SynapseError) as raised:
        resolve(call(*args))
    assert raised.value.code == 403
    return raised.value.errcode


@pytest.fixture
def community() -> tuple[Server, str]:
    """An open community with an admin, a member and somebody of another server."""
    server = start_server()
    space_id = server.create_community("owner", join_mode="open")
    admin = member_join(server, space_id, "admin")
    member_join(server, space_id, "member")
    server.api.remote(FAR, FAR, space_id, "join")
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [admin]})
    server.settle()
    for room_id in channels(server, space_id).values():
        server.api.remote(FAR, FAR, room_id, "join")
    server.settle()
    return server, space_id


ADMIN = "@admin:hs1.usir.test"
PLAIN = "@member:hs1.usir.test"
PEOPLE = (OWNER, ADMIN, PLAIN, FAR)


def test_nobody_can_do_anything_in_a_frozen_community(community: tuple[Server, str]) -> None:
    server, space_id = community
    space = server.api.room(space_id)
    before = {key: event.content for key, event in space.state.items()}
    dissolves_ts = freeze(server, space_id)
    server.settle()

    assert space.content(ev.FROZEN) == {"v": 1, "frozen": True, "dissolves_ts": dissolves_ts}
    marker = space.state[(ev.FROZEN, "")]
    assert marker.sender == SERVICE
    assert space.content(ev.STATUS)["processed_event_id"] == marker.event_id
    rooms = channels(server, space_id)
    assert len(rooms) == 3
    for room_id in rooms.values():
        room = server.api.room(room_id)
        assert not any(can_write(server, user, room_id) for user in PEOPLE)
        assert room.content(plan.PL)[ev.CAUSE_FIELD]["event_id"] == marker.event_id
        assert room.content(plan.PL)["users"] == {OWNER: 90, ADMIN: 50}
        assert room.members() == {SERVICE, *PEOPLE}  # everybody is still there, and reads on
    # Nobody comes in, is let in or is taken out.
    update = server.api.update_room_membership
    server.api.login("new")
    new = "@new:hs1.usir.test"
    assert refused(update, new, new, space_id, "join") == "M_FORBIDDEN"
    for action in ("invite", "kick", "ban"):
        target = new if action == "invite" else PLAIN
        assert refused(update, OWNER, target, space_id, action) == "M_FORBIDDEN"
        assert refused(update, ADMIN, target, space_id, action) == "M_FORBIDDEN"
    # The settings are as they were, for when the operator takes it back.
    changed = {ev.FROZEN, ev.STATUS, plan.PL, plan.JOIN_RULES}
    assert {k: v for k, v in before.items() if k[0] not in changed} == {
        k: e.content for k, e in space.state.items() if k[0] not in changed
    }


def test_members_can_leave_a_frozen_community_and_delete_their_messages(
    community: tuple[Server, str],
) -> None:
    server, space_id = community
    general = channels(server, space_id)["general"]
    mine = server.api.message(PLAIN, general)
    others = server.api.message(FAR, general)
    freeze(server, space_id)
    server.settle()

    room = server.api.room(general)
    assert room.level(PLAIN) >= room.needed("m.room.redaction", False)
    server.api.redact(PLAIN, general, mine.event_id)
    server.api.redact(FAR, general, others.event_id)
    assert not server.api.events[mine.event_id]["content"]
    assert not server.api.events[others.event_id]["content"]
    # Those of others stay, whoever asks.
    kept = server.api.message(PLAIN, general)
    for someone in (OWNER, ADMIN):
        with pytest.raises(SynapseError):
            server.api.redact(someone, general, kept.event_id)

    resolve(server.api.update_room_membership(PLAIN, PLAIN, space_id, "leave"))
    server.settle()
    assert all(server.api.room(r).membership(PLAIN) == "leave" for r in rooms_of(server, space_id))
    # The owner dissolves the community, or stays.
    leave = (OWNER, OWNER, space_id, "leave")
    code = refused(server.api.update_room_membership, *leave)
    assert code == "USIR_COMMUNITY_UNSUPPORTED_CHANGE"


def test_taking_the_closing_back_restores_every_right(community: tuple[Server, str]) -> None:
    server, space_id = community
    until = server.api.clock.now_ms + 3_600_000
    write(server, OWNER, space_id, ev.MUTE, {"v": 1, "until_ts": until}, ev.mute_state_key(PLAIN))
    server.settle()
    before = rights(server, space_id)
    freeze(server, space_id)
    server.settle()
    assert rights(server, space_id) != before
    resolve(server.community.full_passes())
    unfreeze(server, space_id)
    server.settle()
    assert rights(server, space_id) == before
    space = server.api.room(space_id)
    assert space.content(ev.FROZEN) == {"v": 1, "frozen": False}
    assert space.content(ev.STATUS)["rejected"] == []
    member_join(server, space_id, "new")
    write(server, OWNER, space_id, ev.SETTINGS, settings(server, space_id, retention_days=30))


def test_taking_it_back_works_before_a_pass_has_seen_the_freeze(
    community: tuple[Server, str],
) -> None:
    server, space_id = community
    before = rights(server, space_id)
    freeze(server, space_id)
    unfreeze(server, space_id)
    server.settle()
    assert rights(server, space_id) == before
    freeze(server, space_id)
    unfreeze(server, space_id)
    freeze(server, space_id)
    server.settle()
    assert not can_write(server, OWNER, channels(server, space_id)["general"])


def test_the_same_again_writes_nothing(community: tuple[Server, str]) -> None:
    server, space_id = community
    unfreeze(server, space_id)  # never frozen
    assert server.api.room(space_id).content(ev.FROZEN) is None
    dissolves_ts = freeze(server, space_id)
    server.settle()
    written = len(server.api.state_calls)
    freeze(server, space_id, dissolves_ts)
    server.settle()
    assert len(server.api.state_calls) == written


def test_a_frozen_community_is_dissolved_in_the_end(community: tuple[Server, str]) -> None:
    server, space_id = community
    freeze(server, space_id)
    server.settle()
    resolve(server.module.ctx.hooks.close_community(space_id))
    server.settle()
    assert server.api.room(space_id).members() == {SERVICE}


def test_the_owner_can_dissolve_it_meanwhile_and_nothing_brings_it_back(
    community: tuple[Server, str],
) -> None:
    server, space_id = community
    freeze(server, space_id)
    server.settle()
    write(server, OWNER, space_id, ev.DISSOLVED, {"v": 1, "dissolved_ts": server.api.clock.now_ms})
    written = len(server.api.state_calls)
    unfreeze(server, space_id)
    assert len(server.api.state_calls) == written  # already in the space: it is over
    server.settle()
    space = server.api.room(space_id)
    assert space.members() == {SERVICE}
    unfreeze(server, space_id)
    freeze(server, space_id)
    assert space.content(ev.FROZEN)["frozen"] is True


def test_what_another_servers_admin_writes_meanwhile_is_undone() -> None:
    """Their server may not know yet that the community is frozen, or not mind."""
    server = start_server()
    space_id = server.create_community("owner", join_mode="open")
    server.api.remote(FAR, FAR, space_id, "join")
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [FAR]})
    server.settle()
    alice = member_join(server, space_id, "alice")
    server.settle()
    mute = {"v": 1, "until_ts": server.api.clock.now_ms + 3_600_000}
    freeze(server, space_id)
    late = server.api.remote_state(FAR, space_id, ev.MUTE, ev.mute_state_key(alice), mute)
    server.settle()
    space = server.api.room(space_id)
    assert space.content(ev.MUTE, ev.mute_state_key(alice)) == {}
    assert [(r["event_id"], r["reason"]) for r in space.content(ev.STATUS)["rejected"]] == [
        (late.event_id, "unsupported_change")
    ]
    levels = server.api.room(channels(server, space_id)["general"]).content(plan.PL)
    assert levels["users"] == {OWNER: 90, FAR: 50}


def test_whoever_has_an_invitation_comes_in_to_read() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    write(server, OWNER, space_id, ev.SETTINGS, settings(server, space_id, join_mode="invite"))
    server.settle()
    guest = "@guest:hs1.usir.test"
    server.api.login("guest")
    resolve(server.api.update_room_membership(OWNER, guest, space_id, "invite"))
    freeze(server, space_id)
    server.settle()
    member_join(server, space_id, "guest")
    server.settle()
    space = server.api.room(space_id)
    assert space.membership(guest) == "join"
    # It is encrypted: whoever lets them into the channels has to wait like everybody else.
    assert [p["user_id"] for p in space.content(ev.STATUS)["pending_invites"]] == [guest]
    invite = (OWNER, guest, channels(server, space_id)["general"], "invite")
    assert refused(server.api.update_room_membership, *invite) == "M_FORBIDDEN"
    unfreeze(server, space_id)
    server.settle()
    resolve(server.api.update_room_membership(*invite))


def test_applications_wait_until_the_closing_is_taken_back() -> None:
    server = start_server()
    space_id = server.create_community("owner", join_mode="approval")
    applicant = "@applicant:hs2.usir.test"
    server.api.remote(applicant, applicant, space_id, "knock")
    freeze(server, space_id)
    server.settle()
    space = server.api.room(space_id)
    assert space.membership(applicant) == "knock"
    update = server.api.update_room_membership
    assert refused(update, OWNER, applicant, space_id, "invite") == "M_FORBIDDEN"
    assert refused(update, OWNER, applicant, space_id, "kick") == "M_FORBIDDEN"
    late = "@late:hs2.usir.test"
    with pytest.raises(SynapseError):
        server.api.remote(late, late, space_id, "knock")
    unfreeze(server, space_id)
    server.settle()
    assert space.content(plan.JOIN_RULES) == {"join_rule": "knock"}
    resolve(update(OWNER, applicant, space_id, "invite"))


def test_a_restart_finds_the_community_frozen(community: tuple[Server, str]) -> None:
    server, space_id = community
    freeze(server, space_id)  # no pass has seen it yet
    restarted = server.restart()
    resolve(restarted.community.full_passes())
    restarted.settle()
    general = channels(restarted, space_id)["general"]
    assert not can_write(restarted, OWNER, general)
    unfreeze(restarted, space_id)
    restarted.settle()
    assert can_write(restarted, OWNER, general)


def test_other_communities_and_unknown_rooms_are_left_alone(community: tuple[Server, str]) -> None:
    server, space_id = community
    other = server.create_community("owner")
    before = rights(server, other)
    freeze(server, space_id)
    freeze(server, "!elsewhere")
    freeze(server, channels(server, other)["general"])
    server.settle()
    assert rights(server, other) == before
    assert [r for r, t, _ in server.api.state_calls if t == ev.FROZEN] == [space_id]
    assert not [
        e for e in server.api.room(other).timeline if e.type == MEMBER and e.membership == "leave"
    ]
