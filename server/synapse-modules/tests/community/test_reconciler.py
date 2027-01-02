# SPDX-License-Identifier: AGPL-3.0-only
"""The reconciler on a simulated homeserver: from creating a community to dissolving it."""

from __future__ import annotations

import itertools
from typing import Any

import pytest
from synapse.module_api.errors import SynapseError
from wp2_fakes import SERVICE, Server, start_server

from usir_synapse.common.testing import resolve
from usir_synapse.community import events as ev
from usir_synapse.community import matrix, plan
from usir_synapse.community.crossings import JOIN_MS
from usir_synapse.community.joins import KIND_STATE
from usir_synapse.community.matrix import ActionFailed, StateEvent
from usir_synapse.community.reconciler import RETRY_MIN_MS, Reconciler

OWNER = "@owner:hs1.usir.test"


def channels(server: Server, space_id: str) -> dict[str, str]:
    status = server.api.room(space_id).content(ev.STATUS)
    assert status is not None
    return dict(status["channels"])


def can_write(server: Server, user_id: str, room_id: str) -> bool:
    room = server.api.room(room_id)
    return room.level(user_id) >= room.needed("m.room.message", False)


def test_creating_a_community_sets_up_the_space_and_three_channels() -> None:
    server = start_server()
    space_id = server.create_community("owner", join_mode="open")
    space = server.api.room(space_id)
    assert space.creator == SERVICE
    assert space.content("m.room.create")["type"] == "m.space"
    assert space.content("m.room.create")[ev.ORIGIN_FIELD] == {"v": 1, "encrypted": False}
    assert space.membership(OWNER) == "join"
    assert space.content(plan.JOIN_RULES) == {"join_rule": "public"}
    assert space.content(plan.PL)["users"] == {OWNER: 90}
    rooms = channels(server, space_id)
    assert sorted(rooms) == ["announcements", "files", "general"]
    for key, room_id in rooms.items():
        room = server.api.room(room_id)
        assert room.creator == SERVICE
        assert room.membership(OWNER) == "join"
        assert room.content(ev.CHANNEL) == {
            "v": 1,
            "space_id": space_id,
            "key": key,
            "kind": {"general": "chat", "announcements": "announcement", "files": "files"}[key],
        }
        # The creation event says the same, where nobody can change it.
        origin = room.content("m.room.create")[ev.ORIGIN_FIELD]
        assert origin == {**room.content(ev.CHANNEL), "encrypted": False}
        assert room.content(plan.JOIN_RULES) == plan.channel_join_rules(space_id)
        assert space.content(plan.SPACE_CHILD, room_id)["via"] == ["hs1.usir.test"]
        assert room.content(plan.SPACE_PARENT, space_id)["canonical"] is True
        assert room.content(plan.ENCRYPTION_TYPE) is None  # open communities: not encrypted
    general = server.api.room(rooms["general"])
    assert general.content(plan.PL)["events_default"] == 0
    assert general.content(ev.RETENTION) == {"max_lifetime": 90 * ev.DAY_MS}
    assert server.api.room(rooms["announcements"]).content(plan.PL)["events_default"] == 50
    assert server.api.room(rooms["announcements"]).content(ev.RETENTION) is None
    status = space.content(ev.STATUS)
    assert status["rejected"] == [] and "pending_invites" not in status


def member_join(server: Server, space_id: str, localpart: str) -> str:
    user = f"@{localpart}:hs1.usir.test"
    server.api.login(localpart)
    room = server.api.room(space_id)
    if room.content(plan.JOIN_RULES)["join_rule"] != "public" and room.membership(user) != "invite":
        resolve(server.api.update_room_membership(SERVICE, user, space_id, "invite"))
    resolve(server.api.update_room_membership(user, user, space_id, "join"))
    return user


def write(
    server: Server, sender: str, room_id: str, event_type: str, content: dict, state_key: str = ""
) -> None:
    resolve(
        server.api.create_and_send_event_into_room(
            {
                "type": event_type,
                "room_id": room_id,
                "sender": sender,
                "state_key": state_key,
                "content": content,
            }
        )
    )


def settings(server: Server, space_id: str, **changes: object) -> dict:
    current = dict(server.api.room(space_id).content(ev.SETTINGS))
    current.update(changes)
    return current


def test_local_members_follow_the_space_into_every_channel() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    alice = member_join(server, space_id, "alice")
    server.settle()
    assert all(server.api.room(r).membership(alice) == "join" for r in rooms.values())
    # Leaving a channel on one's own is respected.
    resolve(server.api.update_room_membership(alice, alice, rooms["general"], "leave"))
    server.settle()
    assert server.api.room(rooms["general"]).membership(alice) == "leave"
    # Leaving the space removes her from every channel.
    resolve(server.api.update_room_membership(alice, alice, space_id, "leave"))
    server.settle()
    assert all(server.api.room(r).membership(alice) in ("leave", None) for r in rooms.values())
    # Coming back resets the earlier choice.
    member_join(server, space_id, "alice")
    server.settle()
    assert all(server.api.room(r).membership(alice) == "join" for r in rooms.values())
    kicks = server.api.room(rooms["files"]).timeline
    causes = [
        e.content.get(ev.CAUSE_FIELD)
        for e in kicks
        if e.type == plan.MEMBER and e.state_key == alice
    ]
    assert all(c is not None and c["v"] == 1 for c in causes)


@pytest.mark.parametrize("at_once", [False, True])
def test_bans_follow_the_space_and_so_does_the_unban(at_once: bool) -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    bob = member_join(server, space_id, "bob")
    server.settle()
    resolve(server.api.update_room_membership(OWNER, bob, space_id, "ban"))
    server.settle()
    assert all(server.api.room(r).membership(bob) == "ban" for r in rooms.values())
    resolve(server.api.update_room_membership(OWNER, bob, space_id, "unban"))
    if not at_once:
        server.settle()
        assert all(server.api.room(r).membership(bob) == "leave" for r in rooms.values())
    member_join(server, space_id, "bob")
    server.settle()
    assert all(server.api.room(r).membership(bob) == "join" for r in rooms.values())


def test_members_of_other_servers_are_invited_to_every_channel_and_leave_with_the_space() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    carol = "@carol:hs2.usir.test"
    joined = server.api.remote(carol, carol, space_id, "join")
    server.settle()
    for room_id in rooms.values():
        invitation = server.api.room(room_id).state[(plan.MEMBER, carol)]
        assert (invitation.sender, invitation.content["membership"]) == (SERVICE, "invite")
        assert invitation.content[ev.CAUSE_FIELD]["event_id"] == joined.event_id
        server.api.remote(carol, carol, room_id, "join")
    server.settle()
    assert all(server.api.room(r).membership(carol) == "join" for r in rooms.values())
    # A channel she leaves herself stays left.
    server.api.remote(carol, carol, rooms["general"], "leave")
    server.settle()
    resolve(server.community.full_passes())
    assert server.api.room(rooms["general"]).membership(carol) == "leave"
    server.api.remote(carol, carol, space_id, "leave")
    server.settle()
    assert all(server.api.room(r).membership(carol) == "leave" for r in rooms.values())


def test_an_invitation_refused_because_the_member_just_joined_counts_as_done(
    caplog: pytest.LogCaptureFixture,
) -> None:
    server = start_server()
    space_id = server.create_community("owner")
    general = channels(server, space_id)["general"]
    carol = "@carol:hs2.usir.test"

    def joins_first(_sender: str, target: str, room_id: str, membership: str) -> bool:
        # Her app does not wait for the invitation: space members may join.
        if (target, room_id, membership) != (carol, general, "invite"):
            return False
        server.api.remote(carol, carol, general, "join")
        return True

    refusal = SynapseError(403, f"{carol} is already in the room.", "M_FORBIDDEN")
    server.api.membership_failures.append((joins_first, refusal))
    server.api.remote(carol, carol, space_id, "join")
    server.settle()
    assert server.api.room(general).membership(carol) == "join"
    assert not [r for r in caplog.records if r.levelname == "WARNING"]


def joining_general(server: Server) -> tuple[str, dict[str, str]]:
    """A member of another server whose app does not wait for the invitations: her server
    asked for her join of the chat channel before the reconciler looked."""
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    carol = "@carol:hs2.usir.test"
    server.api.remote(carol, carol, space_id, "join")
    federation = server.api._hs.get_federation_handler()
    resolve(federation.on_make_join_request("hs2.usir.test", rooms["general"], carol))
    server.settle(horizon_ms=JOIN_MS // 2)
    seen = {key: server.api.room(room_id).membership(carol) for key, room_id in rooms.items()}
    assert seen == {"announcements": "invite", "files": "invite", "general": None}
    return carol, rooms


def test_a_member_who_is_joining_a_channel_is_not_invited_to_it() -> None:
    server = start_server()
    carol, rooms = joining_general(server)
    server.api.remote(carol, carol, rooms["general"], "join")
    assert server.community.under_way.wait_ms(rooms["general"], carol) == 0
    server.settle()
    assert server.api.room(rooms["general"]).membership(carol) == "join"
    assert (SERVICE, carol, rooms["general"], "invite") not in server.api.membership_calls


def test_a_member_whose_join_does_not_arrive_is_invited_after_all() -> None:
    server = start_server()
    carol, rooms = joining_general(server)
    server.settle(horizon_ms=JOIN_MS)
    assert server.api.room(rooms["general"]).membership(carol) == "invite"


def test_admins_get_their_level_in_the_space_and_every_channel() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    dave = member_join(server, space_id, "dave")
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [dave]})
    server.settle()
    assert server.api.room(space_id).content(plan.PL)["users"] == {OWNER: 90, dave: 50}
    for room_id in rooms.values():
        pl = server.api.room(room_id).content(plan.PL)
        assert pl["users"] == {OWNER: 90, dave: 50}
        assert pl[ev.CAUSE_FIELD]["event_id"].startswith("$")
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": []})
    server.settle()
    assert server.api.room(rooms["general"]).content(plan.PL)["users"] == {OWNER: 90}


def test_mutes_lower_the_member_in_every_channel_until_they_end() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    erin = member_join(server, space_id, "erin")
    until = server.api.clock.now_ms + 3_600_000
    write(server, OWNER, space_id, ev.MUTE, {"v": 1, "until_ts": until}, ev.mute_state_key(erin))
    server.settle()
    assert all(server.api.room(r).content(plan.PL)["users"][erin] == -1 for r in rooms.values())
    server.api.advance(3_600_001)
    server.settle()
    assert all(erin not in server.api.room(r).content(plan.PL)["users"] for r in rooms.values())


def muted_in(server: Server, space_id: str) -> list[set[str]]:
    """Who is muted in each channel."""
    levels = [
        server.api.room(room_id).content(plan.PL)["users"]
        for room_id in channels(server, space_id).values()
    ]
    return [{user for user, level in users.items() if level < 0} for users in levels]


def test_a_mute_ends_on_time_when_the_pass_before_took_long(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """In a big community a pass takes a minute."""
    server = start_server()
    space_id = server.create_community("owner")
    erin = member_join(server, space_id, "erin")
    server.settle()
    until = server.api.clock.now_ms + 90_000
    look = Reconciler._sync_members

    async def slowly(*args: Any, **kwargs: Any) -> None:
        server.api.clock.advance(60_000)
        await look(*args, **kwargs)

    with monkeypatch.context() as patch:
        patch.setattr(Reconciler, "_sync_members", slowly)
        write(server, OWNER, space_id, ev.MUTE, {"v": 1, "until_ts": until}, erin[1:])
        member_join(server, space_id, "frank")
        server.api.advance(server.community.reconciler.debounce_ms)
    assert until - server.api.clock.now_ms < 30_000
    assert muted_in(server, space_id) == [{erin}] * 3
    server.api.advance(until - server.api.clock.now_ms)
    assert muted_in(server, space_id) == [{erin}] * 3
    server.settle(horizon_ms=1)
    assert muted_in(server, space_id) == [set()] * 3


def test_a_mute_ends_although_somebody_comes_in_that_moment(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """The pass that lets them in comes just before the one that was to follow the end of the
    mute. The mute of somebody else goes on."""
    server = start_server()
    space_id = server.create_community("owner")
    erin = member_join(server, space_id, "erin")
    grace = member_join(server, space_id, "grace")
    now, hour_ms = server.api.clock.now_ms, 3_600_000
    for user, until in ((erin, now + hour_ms), (grace, now + ev.DAY_MS)):
        write(server, OWNER, space_id, ev.MUTE, {"v": 1, "until_ts": until}, user[1:])
    server.settle()
    assert muted_in(server, space_id) == [{erin, grace}] * 3
    server.api.clock.advance(hour_ms)
    frank = member_join(server, space_id, "frank")
    resolve(server.community.reconciler.run(space_id))
    assert server.api.room(channels(server, space_id)["general"]).membership(frank) == "join"
    assert muted_in(server, space_id) == [{grace}] * 3
    # While no mute ends, whoever comes makes nobody read the settings of every channel.
    read: list[Any] = []

    async def reads(*args: Any) -> None:
        read.append(args)

    monkeypatch.setattr(Reconciler, "_apply_settings", reads)
    member_join(server, space_id, "heidi")
    resolve(server.community.reconciler.run(space_id))
    assert not read


def test_muting_everyone_raises_the_send_level_of_every_channel() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    write(server, OWNER, space_id, ev.MUTE_ALL, {"v": 1, "enabled": True})
    server.settle()
    assert {server.api.room(r).content(plan.PL)["events_default"] for r in rooms.values()} == {50}
    write(server, OWNER, space_id, ev.MUTE_ALL, {"v": 1, "enabled": False})
    server.settle()
    assert server.api.room(rooms["general"]).content(plan.PL)["events_default"] == 0
    assert server.api.room(rooms["files"]).content(plan.PL)["events_default"] == 0


def test_a_remote_admins_mute_of_the_owner_is_rejected_and_undone() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    frank = "@frank:hs2.usir.test"
    server.api.remote(frank, frank, space_id, "join")
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [frank]})
    server.settle()
    until = server.api.clock.now_ms + 3_600_000
    bad = server.api.remote_state(
        frank, space_id, ev.MUTE, ev.mute_state_key(OWNER), {"v": 1, "until_ts": until}
    )
    server.settle()
    space = server.api.room(space_id)
    assert space.content(ev.MUTE, ev.mute_state_key(OWNER)) == {}  # written back
    assert OWNER not in [
        u
        for r in rooms.values()
        for u, lvl in server.api.room(r).content(plan.PL)["users"].items()
        if lvl < 0
    ]
    assert space.content(ev.STATUS)["rejected"] == [
        {
            "event_id": bad.event_id,
            "type": ev.MUTE,
            "reason": "invalid_mute_target",
            "state_key": ev.mute_state_key(OWNER),
        }
    ]
    # A valid mute by the same admin works.
    grace = member_join(server, space_id, "grace")
    server.api.remote_state(
        frank, space_id, ev.MUTE, ev.mute_state_key(grace), {"v": 1, "until_ts": until}
    )
    server.settle()
    assert server.api.room(rooms["general"]).content(plan.PL)["users"][grace] == -1


def longest_names(count: int) -> list[str]:
    """People of another server with the longest names there can be."""
    server_name = ":hs2.usir.test"
    return [f"@{n:0{254 - len(server_name)}d}{server_name}" for n in range(count)]


def test_more_mutes_than_there_may_be_are_undone_and_hold_nothing_up() -> None:
    """Every channel lists who is muted, in an event that cannot be larger than 64 KiB. Once
    it was, nobody could be muted, appointed or dismissed any more."""
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    frank = "@frank:hs2.usir.test"
    server.api.remote(frank, frank, space_id, "join")
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [frank]})
    server.settle()
    people = longest_names(260)
    until = {"v": 1, "until_ts": server.api.clock.now_ms + 3_600_000}
    for user in people:
        server.api.remote_state(frank, space_id, ev.MUTE, ev.mute_state_key(user), until)
    server.settle()
    space = server.api.room(space_id)
    muted = [user for user in people if space.content(ev.MUTE, ev.mute_state_key(user))]
    assert muted == people[:200]
    reasons = {entry["reason"] for entry in space.content(ev.STATUS)["rejected"]}
    assert reasons == {"limit_exceeded"}
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": []})
    server.settle()
    for room_id in rooms.values():
        levels = server.api.room(room_id).content(plan.PL)["users"]
        assert levels == {OWNER: 90, **dict.fromkeys(muted, -1)}


def test_a_community_with_more_muted_than_fit_still_follows_its_owner() -> None:
    """Mutes from before there was a limit: as many count as fit, and the owner and the admins
    come first."""
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    grace = member_join(server, space_id, "grace")
    until = {"v": 1, "until_ts": server.api.clock.now_ms + 3_600_000}
    for n, user in enumerate(longest_names(300)):
        key = (space_id, ev.MUTE, ev.mute_state_key(user))
        resolve(server.community.store.accept(*key, f"$old{n}", until, 0))
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [grace]})
    server.settle()
    for room_id in rooms.values():
        levels = server.api.room(room_id).content(plan.PL)["users"]
        assert (levels.pop(OWNER), levels.pop(grace)) == (90, 50)
        assert 200 < len(levels) < 300 and set(levels.values()) == {-1}


def test_a_mute_of_nobody_is_emptied_once() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    channels(server, space_id)
    frank = "@frank:hs2.usir.test"
    server.api.remote(frank, frank, space_id, "join")
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [frank]})
    server.settle()
    until = server.api.clock.now_ms + 3_600_000
    server.api.remote_state(frank, space_id, ev.MUTE, "nobody", {"v": 1, "until_ts": until})
    server.settle()
    assert server.api.room(space_id).content(ev.MUTE, "nobody") == {}
    member_join(server, space_id, "grace")  # another pass
    server.settle()
    assert server.api.state_calls.count((space_id, ev.MUTE, "nobody")) == 1


def test_a_mute_ends_when_its_target_becomes_admin() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    heidi = member_join(server, space_id, "heidi")
    until = server.api.clock.now_ms + 3_600_000
    write(server, OWNER, space_id, ev.MUTE, {"v": 1, "until_ts": until}, ev.mute_state_key(heidi))
    server.settle()
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [heidi]})
    server.settle()
    assert server.api.room(space_id).content(ev.MUTE, ev.mute_state_key(heidi)) == {}
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": []})
    server.settle()
    assert heidi not in server.api.room(rooms["general"]).content(plan.PL)["users"]


def test_a_mute_holds_whatever_the_owner_decides_next() -> None:
    """When the service account gets to look at it, only the last list of admins is left: it
    says neither that ivan was one, who has muted somebody, nor that he no longer was when
    the owner muted him."""
    server = start_server()
    space_id, rooms, ivan, judy = with_admins(server)
    kim = member_join(server, space_id, "kim")
    server.settle()
    until = {"v": 1, "until_ts": server.api.clock.now_ms + 3_600_000}
    write(server, ivan, space_id, ev.MUTE, until, ev.mute_state_key(kim))
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": []})
    write(server, OWNER, space_id, ev.MUTE, until, ev.mute_state_key(ivan))
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [judy]})
    server.settle()
    assert server.api.room(space_id).content(ev.STATUS)["rejected"] == []
    levels = {OWNER: 90, judy: 50, ivan: -1, kim: -1}
    assert all(server.api.room(r).content(plan.PL)["users"] == levels for r in rooms[1:])


def test_a_dismissal_holds_when_the_new_admin_leaves_at_once() -> None:
    server = start_server()
    space_id, rooms, _, _ = with_admins(server)
    kim = member_join(server, space_id, "kim")
    server.settle()
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [kim]})
    resolve(server.api.update_room_membership(kim, kim, space_id, "leave"))
    server.settle()
    space = server.api.room(space_id)
    assert space.content(ev.STATUS)["rejected"] == []
    assert space.content(ev.ROLES) == {"v": 1, "admins": [kim]}  # who comes back is one again
    assert all(server.api.room(r).content(plan.PL)["users"] == {OWNER: 90, kim: 50} for r in rooms)


def test_transferring_ownership_swaps_the_two_levels_everywhere() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    ivan = member_join(server, space_id, "ivan")
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [ivan]})
    server.settle()
    write(server, OWNER, space_id, ev.SETTINGS, settings(server, space_id, owner=ivan))
    server.settle()
    assert server.api.room(space_id).content(plan.PL)["users"] == {ivan: 90}
    assert all(server.api.room(r).content(plan.PL)["users"] == {ivan: 90} for r in rooms.values())
    assert server.community.reconciler.spaces == {space_id}
    row = resolve(server.community.store.space(space_id))
    assert row is not None and row.owner == ivan
    # The new owner can do everything at once, the old one nothing.
    write(server, ivan, space_id, ev.ROLES, {"v": 1, "admins": [OWNER]})
    server.settle()
    assert server.api.room(space_id).content(plan.PL)["users"] == {ivan: 90, OWNER: 50}


def with_admins(server: Server) -> tuple[str, list[str], str, str]:
    """A community with its rooms and two admins, ivan and judy."""
    space_id = server.create_community("owner")
    rooms = [space_id, *channels(server, space_id).values()]
    ivan, judy = (member_join(server, space_id, name) for name in ("ivan", "judy"))
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [ivan, judy]})
    server.settle()
    return space_id, rooms, ivan, judy


def test_an_admin_who_became_owner_keeps_no_rights_after_handing_on() -> None:
    server = start_server()
    space_id, rooms, ivan, judy = with_admins(server)
    kim = member_join(server, space_id, "kim")
    write(server, OWNER, space_id, ev.SETTINGS, settings(server, space_id, owner=ivan))
    server.settle()
    space = server.api.room(space_id)
    assert space.content(ev.ROLES) == {"v": 1, "admins": [judy]}
    assert space.state[(ev.ROLES, "")].sender == SERVICE
    write(server, ivan, space_id, ev.SETTINGS, settings(server, space_id, owner=kim))
    server.settle()
    assert space.content(ev.ROLES) == {"v": 1, "admins": [judy]}
    assert all(server.api.room(r).content(plan.PL)["users"] == {kim: 90, judy: 50} for r in rooms)
    # The new owner may appoint them again.
    write(server, kim, space_id, ev.ROLES, {"v": 1, "admins": [ivan]})
    server.settle()
    assert all(server.api.room(r).content(plan.PL)["users"] == {kim: 90, ivan: 50} for r in rooms)


def test_a_transfer_that_a_restart_cut_off_leaves_the_owner_no_admin_either() -> None:
    server = start_server()
    space_id, rooms, ivan, judy = with_admins(server)
    kim = member_join(server, space_id, "kim")
    write(server, OWNER, space_id, ev.SETTINGS, settings(server, space_id, owner=ivan))
    # The pass got as far as taking the new settings down, not to the list of admins.
    event = server.api.room(space_id).state[(ev.SETTINGS, "")]
    store, now = server.community.store, server.api.clock.now_ms
    resolve(store.accept(space_id, ev.SETTINGS, "", event.event_id, event.content, now))
    resolve(store.update_space(space_id, now, owner=ivan))
    server = server.restart()
    server.settle()
    write(server, ivan, space_id, ev.SETTINGS, settings(server, space_id, owner=kim))
    server.settle()
    assert server.api.room(space_id).content(ev.ROLES) == {"v": 1, "admins": [judy]}
    assert all(server.api.room(r).content(plan.PL)["users"] == {kim: 90, judy: 50} for r in rooms)


def test_what_could_not_be_written_back_is_tried_again(monkeypatch: pytest.MonkeyPatch) -> None:
    server = start_server()
    space_id, _, ivan, judy = with_admins(server)
    frank = "@frank:hs2.usir.test"
    server.api.remote(frank, frank, space_id, "join")
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [ivan, judy, frank]})
    server.settle()
    send = server.api.create_and_send_event_into_room

    async def no_settings(event: dict[str, Any]) -> Any:
        if event["sender"] == SERVICE and event["type"] in ev.DESIRED_TYPES:
            raise SynapseError(500, "the database went away")
        return await send(event)

    monkeypatch.setattr(server.api, "create_and_send_event_into_room", no_settings)
    mute = ev.mute_state_key(OWNER)
    until = server.api.clock.now_ms + 3_600_000
    server.api.remote_state(frank, space_id, ev.MUTE, mute, {"v": 1, "until_ts": until})
    write(server, OWNER, space_id, ev.SETTINGS, settings(server, space_id, owner=ivan))
    server.settle()
    space = server.api.room(space_id)
    assert space.content(ev.MUTE, mute) == {"v": 1, "until_ts": until}
    assert space.content(ev.ROLES)["admins"] == [ivan, judy, frank]
    monkeypatch.undo()
    server.settle(horizon_ms=60 * MINUTE)  # nothing else happens in the community meanwhile
    assert space.content(ev.MUTE, mute) == {}
    assert space.content(ev.ROLES)["admins"] == [judy, frank]


class NoSpace:
    """Synapse cannot store these events of the service account, as when its disk is full."""

    def __init__(self, server: Server, *which: tuple[str | None, str]) -> None:
        """``which``: a room, None being every room, and the type of an event."""
        self.which = set(which)
        self._rooms = server.community.rooms
        self._send_state, self._rooms.send_state = self._rooms.send_state, self

    async def __call__(self, sender: str, room_id: str, event_type: str, *rest: Any) -> str:
        if self.which & {(None, event_type), (room_id, event_type)}:
            raise ActionFailed("send_state", None, "DiskFull", None)
        return await self._send_state(sender, room_id, event_type, *rest)


@pytest.mark.parametrize("types", [{plan.PL}, {ev.STATUS}, {plan.PL, ev.STATUS}])
@pytest.mark.parametrize("appointed", [True, False])
def test_rights_that_could_not_be_written_are_tried_again(types: set[str], appointed: bool) -> None:
    """Somebody gets what they were given, or loses it, as soon as the server can write again,
    though nothing else happens in the community; and the app hears of it."""
    server = start_server()
    space_id = server.create_community("owner")
    alice = member_join(server, space_id, "alice")
    rooms = [server.api.room(r) for r in (space_id, *channels(server, space_id).values())]
    if not appointed:
        write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [alice]})
        server.settle()
    before = rooms[0].content(ev.STATUS)
    no_space = NoSpace(server, *((None, event_type) for event_type in types))
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [alice] if appointed else []})
    server.api.advance(server.community.reconciler.debounce_ms)
    assert (rooms[0].content(ev.STATUS) == before) == (ev.STATUS in types)
    assert ({room.level(alice) for room in rooms} == {0 if appointed else 50}) == (plan.PL in types)
    no_space.which.clear()
    server.settle(horizon_ms=RETRY_MIN_MS)
    assert {room.level(alice) for room in rooms} == {50 if appointed else 0}
    change = rooms[0].state[ev.ROLES, ""].event_id
    assert rooms[0].content(ev.STATUS)["processed_event_id"] == change


def test_switching_to_approval_encrypts_every_channel_and_keeps_new_members_waiting() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    write(server, OWNER, space_id, ev.SETTINGS, settings(server, space_id, join_mode="approval"))
    server.settle()
    assert server.api.room(space_id).content(plan.JOIN_RULES) == {"join_rule": "knock"}
    assert all(
        server.api.room(r).content(plan.ENCRYPTION_TYPE) == plan.ENCRYPTION for r in rooms.values()
    )
    # A new member waits for the approver's invitations, which carry the history keys.
    judy = member_join(server, space_id, "judy")
    server.settle()
    assert all(server.api.room(r).membership(judy) is None for r in rooms.values())
    status = server.api.room(space_id).content(ev.STATUS)
    assert status["pending_total"] == 1
    (entry,) = status["pending_invites"]
    assert entry["user_id"] == judy
    assert entry["channels"] == ["general", "announcements", "files"]  # in channel order
    for key in ("announcements", "files"):
        resolve(server.api.update_room_membership(OWNER, judy, rooms[key], "invite"))
    server.settle()
    status = server.api.room(space_id).content(ev.STATUS)
    assert status["pending_invites"][0]["channels"] == ["general"]
    resolve(server.api.update_room_membership(OWNER, judy, rooms["general"], "invite"))
    server.settle()
    assert "pending_invites" not in server.api.room(space_id).content(ev.STATUS)


def test_nobody_waits_for_a_channel_that_was_removed() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    space = server.api.room(space_id)
    write(server, OWNER, space_id, ev.SETTINGS, settings(server, space_id, join_mode="approval"))
    fixed = space.content(ev.CHANNELS)["channels"]
    books = {"key": "books", "name": "书单", "kind": "chat", "order": 3}
    write(server, OWNER, space_id, ev.CHANNELS, {"v": 1, "channels": [*fixed, books]})
    server.settle()
    rooms = channels(server, space_id)
    judy, kim = (member_join(server, space_id, name) for name in ("judy", "kim"))
    server.settle()
    for key in rooms.keys() - {"books"}:
        resolve(server.api.update_room_membership(OWNER, kim, rooms[key], "invite"))
    server.settle()

    def waiting() -> dict[str, list[str]]:
        entries = space.content(ev.STATUS).get("pending_invites", [])
        return {entry["user_id"]: entry["channels"] for entry in entries}

    keys = [channel["key"] for channel in fixed]
    assert waiting() == {judy: [*keys, "books"], kim: ["books"]}
    write(server, OWNER, space_id, ev.CHANNELS, {"v": 1, "channels": fixed})
    server.settle()
    assert waiting() == {judy: keys}
    assert space.content(ev.STATUS)["pending_total"] == 1


def test_switching_to_invite_only_encrypts_every_channel_and_later_ones_too() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    write(server, OWNER, space_id, ev.SETTINGS, settings(server, space_id, join_mode="invite"))
    server.settle()
    assert server.api.room(space_id).content(plan.JOIN_RULES) == {"join_rule": "invite"}
    current = server.api.room(space_id).content(ev.CHANNELS)
    added = {"key": "books", "name": "书单", "kind": "chat", "order": 3}
    write(server, OWNER, space_id, ev.CHANNELS, {"v": 1, "channels": [*current["channels"], added]})
    server.settle()
    rooms = channels(server, space_id)
    assert set(rooms) == {"general", "announcements", "files", "books"}
    assert all(
        server.api.room(r).content(plan.ENCRYPTION_TYPE) == plan.ENCRYPTION for r in rooms.values()
    )
    # Only the channel that was created encrypted has it in its creation event.
    created = {k: server.api.room(r).content("m.room.create") for k, r in rooms.items()}
    assert {k for k, content in created.items() if content[ev.ORIGIN_FIELD]["encrypted"]} == {
        "books"
    }


def test_a_new_channel_takes_in_everyone_at_once() -> None:
    server = start_server()
    space_id = server.create_community("owner", join_mode="approval")
    local = [member_join(server, space_id, f"m{i}") for i in range(5)]
    remote = "@kim:hs2.usir.test"
    resolve(server.api.update_room_membership(OWNER, remote, space_id, "invite"))
    server.api.remote(remote, remote, space_id, "join")
    server.settle()
    current = server.api.room(space_id).content(ev.CHANNELS)
    added = {"key": "books", "name": "书单", "kind": "chat", "order": 3}
    write(server, OWNER, space_id, ev.CHANNELS, {"v": 1, "channels": [*current["channels"], added]})
    server.settle()
    rooms = channels(server, space_id)
    books = server.api.room(rooms["books"])
    assert all(books.membership(user) == "join" for user in [OWNER, *local])
    assert books.membership(remote) == "invite"
    assert books.content(plan.ENCRYPTION_TYPE) == plan.ENCRYPTION
    assert books.content(plan.NAME) == {"name": "书单"}
    assert server.api.room(space_id).content(plan.SPACE_CHILD, rooms["books"])[
        "order"
    ] == plan.child_order(3)
    # Founders of the new channel are not waiting for it.
    status = server.api.room(space_id).content(ev.STATUS)
    assert all("books" not in entry["channels"] for entry in status.get("pending_invites", []))


@pytest.mark.parametrize("fails", ["settings", "members"])
def test_a_new_channel_takes_in_everyone_although_a_pass_failed(
    monkeypatch: pytest.MonkeyPatch, fails: str
) -> None:
    """The channel was there by then. So it is not new for the next pass."""
    server = start_server()
    space_id = server.create_community("owner")
    alice = member_join(server, space_id, "alice")
    server.settle()
    reconciler, tries = server.community.reconciler, itertools.count()
    name = {"settings": "_apply_settings", "members": "_sync_members"}[fails]
    goes_well = getattr(reconciler, name)

    async def at_first(*args: Any, **kwargs: Any) -> None:
        if next(tries) == 0:
            raise RuntimeError("the database went away")
        await goes_well(*args, **kwargs)

    monkeypatch.setattr(reconciler, name, at_first)
    added = {"key": "books", "name": "书单", "kind": "chat", "order": 3}
    listed = server.api.room(space_id).content(ev.CHANNELS)["channels"]
    write(server, OWNER, space_id, ev.CHANNELS, {"v": 1, "channels": [*listed, added]})
    server.api.advance(reconciler.debounce_ms)
    books = server.api.room(channels_from_db(server, space_id)["books"])
    assert books.members() == {SERVICE}
    server.settle(horizon_ms=RETRY_MIN_MS)
    assert books.members() == {SERVICE, OWNER, alice}


def rename(server: Server, room_id: str, user: str, name: str) -> None:
    """Someone shows with another name in a room from now on, as Synapse writes it into every
    room of a user whose profile changes, and the app for a nickname in a community."""
    if server.api.is_mine(user):
        change = server.api.update_room_membership
        resolve(change(user, user, room_id, "join", {"displayname": name}))
    else:
        server.api.remote(user, user, room_id, "join", displayname=name)


def test_a_new_name_does_not_undo_that_someone_left_a_channel() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    bob, kim = member_join(server, space_id, "bob"), "@kim:hs2.usir.test"
    server.api.remote(kim, kim, space_id, "join")
    server.settle()
    general = server.api.room(channels(server, space_id)["general"])
    server.api.remote(kim, kim, general.room_id, "join")
    resolve(server.api.update_room_membership(bob, bob, general.room_id, "leave"))
    server.api.remote(kim, kim, general.room_id, "leave")
    for name in ("新名字", "又一个"):
        server.api.clock.advance(MINUTE)
        rename(server, space_id, bob, name)
        rename(server, space_id, kim, name)
        server.settle()
        assert (general.membership(bob), general.membership(kim)) == ("leave", "leave")
    restarted = server.restart()
    restarted.settle()
    assert (general.membership(bob), general.membership(kim)) == ("leave", "leave")
    # Whoever comes back into the community gets all channels again.
    resolve(restarted.api.update_room_membership(bob, bob, space_id, "leave"))
    restarted.settle()
    member_join(restarted, space_id, "bob")
    rename(restarted, space_id, bob, "回来了")
    restarted.settle()
    assert general.membership(bob) == "join"


def test_nobody_has_the_reconciler_look_back_over_names_without_end(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    server = start_server()
    space_id, kim = server.create_community("owner"), "@kim:hs2.usir.test"
    joined = server.api.remote(kim, kim, space_id, "join")
    for number in range(5):
        rename(server, space_id, kim, str(number))
    rooms, key = server.community.rooms, (plan.MEMBER, kim)
    latest = resolve(rooms.state(space_id, [key]))[key]
    assert resolve(rooms.entered(latest)).event_id == joined.event_id
    monkeypatch.setattr(matrix, "MAX_NAMES", 3)
    assert resolve(rooms.entered(latest)).content["displayname"] == "1"


def test_a_new_name_starts_no_new_wait_for_an_invitation() -> None:
    server = start_server()
    space_id = server.create_community("owner", join_mode="approval")
    judy = member_join(server, space_id, "judy")
    server.settle()
    space = server.api.room(space_id)

    def waiting() -> list[dict[str, Any]]:
        entries = space.content(ev.STATUS)["pending_invites"]
        return [entry for entry in entries if entry["user_id"] == judy]

    before = waiting()
    assert len(before) == 1
    server.api.clock.advance(MINUTE)
    rename(server, space_id, judy, "新名字")
    server.settle()
    assert waiting() == before

    # She is there before the next channel is, so she waits for nobody to get into it, also
    # when she changes her name before it is her turn.
    def renamed_before(_sender: str, target: str, room_id: str, change: str) -> bool:
        if (target, change) != (judy, "join") or room_id == space_id:
            return False
        server.api.clock.advance(1000)
        rename(server, space_id, judy, "又一个")
        return True

    server.api.membership_failures.append((renamed_before, SynapseError(500, "busy", "M_UNKNOWN")))
    room_id, _ = add_channel(server, space_id, "books")
    assert server.api.membership_failures == []
    books = server.api.room(room_id)
    assert books.membership(judy) == "join"
    assert books.content(plan.MEMBER, judy)["displayname"] == "又一个"
    assert books.content(plan.MEMBER, judy)[ev.CAUSE_FIELD] == ev.cause(
        space.state[(ev.CHANNELS, "")].event_id
    )
    assert waiting() == before


MINUTE = 60_000
DAY = 1440 * MINUTE


def delete_ended(server: Server, wait_ms: int) -> list[str]:
    """The periodic deletion ``wait_ms`` from now; returns the rooms it deleted."""
    server.api.clock.advance(wait_ms)
    before = len(server.api.deleted_rooms)
    server.api.run_looping_call("usir_community_ended_rooms")
    return server.api.deleted_rooms[before:]


def test_rooms_that_are_over_are_looked_for_every_minute() -> None:
    """The other servers delete theirs ten minutes after the end as well (``retention``)."""
    calls = start_server().api.looping_calls
    assert [c.msec for c in calls if c.desc == "usir_community_ended_rooms"] == [MINUTE]


def refuse_kick(server: Server, user_id: str, room_id: str) -> dict[str, bool]:
    """Synapse fails to take this member out of this room while the answer's ``on``."""
    fails = {"on": True}

    def refused(_sender: str, target: str, room: str, membership: str) -> bool:
        return fails["on"] and (target, room, membership) == (user_id, room_id, "kick")

    server.api.membership_failures.append((refused, SynapseError(500, "down", "M_UNKNOWN")))
    return fails


def add_channel(server: Server, space_id: str, key: str) -> tuple[str, dict[str, Any]]:
    """One more chat channel; returns its room and the channel list without it."""
    before = server.api.room(space_id).content(ev.CHANNELS)
    added = {"key": key, "name": "游戏", "kind": "chat", "order": 3}
    write(server, OWNER, space_id, ev.CHANNELS, {"v": 1, "channels": [*before["channels"], added]})
    server.settle()
    return channels(server, space_id)[key], before


def test_a_removed_channel_falls_silent_and_goes_minutes_later_with_everyone_in_it() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    alice = member_join(server, space_id, "alice")
    games, without = add_channel(server, space_id, "games")
    assert can_write(server, alice, games)
    calls = len(server.api.membership_calls)
    write(server, OWNER, space_id, ev.CHANNELS, without)
    server.settle()
    assert "games" not in channels(server, space_id)
    assert server.api.room(space_id).content(plan.SPACE_CHILD, games) == {}
    assert not can_write(server, alice, games) and not can_write(server, OWNER, games)
    # Taking thousands of people out one by one would take minutes.
    assert server.api.membership_calls[calls:] == []
    assert server.api.room(games).members() == {SERVICE, OWNER, alice}
    # Phones that are syncing learn that it is over before it goes.
    assert delete_ended(server, 9 * MINUTE) == []
    server = server.restart()
    server.settle()
    assert delete_ended(server, MINUTE) == [games]
    assert games not in {r.room_id for r in resolve(server.community.store.all_channels())}
    assert server.community.reconciler.space_of(games) is None
    assert set(channels(server, space_id).values()) <= set(server.api.rooms)
    assert delete_ended(server, 10 * MINUTE) == []


def test_a_removed_channel_that_does_not_fall_silent_is_tried_again(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    server = start_server()
    space_id = server.create_community("owner")
    alice = member_join(server, space_id, "alice")
    games, without = add_channel(server, space_id, "games")
    send_state = server.community.rooms.send_state
    tries: list[int] = []

    async def fails_at_first(sender: str, room_id: str, event_type: str, *rest: Any) -> str:
        if (room_id, event_type) == (games, plan.PL):
            tries.append(server.api.clock.now_ms)
            if len(tries) <= 3:
                raise ActionFailed("send_state", 500, "M_UNKNOWN", None)
        return await send_state(sender, room_id, event_type, *rest)

    monkeypatch.setattr(server.community.rooms, "send_state", fails_at_first)
    write(server, OWNER, space_id, ev.CHANNELS, without)
    server.api.advance(server.community.reconciler.debounce_ms)
    assert can_write(server, alice, games)
    server.settle()  # nothing else happens in the community meanwhile
    assert not can_write(server, alice, games)
    gaps = [b - a for a, b in itertools.pairwise(tries)]
    assert gaps == [RETRY_MIN_MS, 2 * RETRY_MIN_MS, 4 * RETRY_MIN_MS]
    # It counts as over from then on.
    since = server.api.clock.now_ms - tries[-1]
    assert delete_ended(server, 10 * MINUTE - since - 1) == []
    assert delete_ended(server, 1) == [games]


def test_other_servers_do_not_keep_invitations_to_a_removed_channel() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    carol, dave = "@carol:hs2.usir.test", "@dave:hs2.usir.test"
    for user in (carol, dave):
        server.api.remote(user, user, space_id, "join")
    games, without = add_channel(server, space_id, "games")
    server.api.remote(dave, dave, games, "join")
    write(server, OWNER, space_id, ev.CHANNELS, without)
    server.settle()
    room = server.api.room(games)
    assert (room.membership(carol), room.membership(dave)) == ("invite", "join")
    calls = len(server.api.membership_calls)
    assert delete_ended(server, 10 * MINUTE) == [games]
    assert server.api.membership_calls[calls:] == [(SERVICE, carol, games, "kick")]
    removal = room.state[(plan.MEMBER, carol)]
    listing = server.api.room(space_id).state[(ev.CHANNELS, "")]
    assert removal.content[ev.CAUSE_FIELD]["event_id"] == listing.event_id


def test_a_room_that_could_not_be_deleted_is_tried_again() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    games, without = add_channel(server, space_id, "games")
    write(server, OWNER, space_id, ev.CHANNELS, without)
    server.settle()
    server.api._hs.pagination.failures.append(RuntimeError("database gone"))
    assert delete_ended(server, 10 * MINUTE) == []
    assert delete_ended(server, 10 * MINUTE) == [games]


def test_a_pass_stopped_half_way_is_completed_after_a_restart() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    members = [member_join(server, space_id, f"p{i}") for i in range(30)]
    server.settle()

    class Crash(BaseException):
        pass

    current = server.api.room(space_id).content(ev.CHANNELS)
    added = {"key": "late", "name": "后来的", "kind": "chat", "order": 3}
    calls = len(server.api.membership_calls)
    server.api.membership_failures.append(
        (lambda *args: len(server.api.membership_calls) > calls + 12, Crash())
    )
    write(server, OWNER, space_id, ev.CHANNELS, {"v": 1, "channels": [*current["channels"], added]})
    try:
        server.settle()
    except Crash:
        pass
    else:
        raise AssertionError("the pass should have crashed")
    late = channels_from_db(server, space_id)["late"]
    joined = server.api.room(late).members()
    assert 0 < len(joined - {SERVICE}) < 31  # half-way
    restarted = server.restart()
    restarted.settle()
    room = restarted.api.room(late)
    assert room.members() == {SERVICE, OWNER, *members}
    assert channels(restarted, space_id)["late"] == late


def test_a_channel_whose_creation_a_restart_cut_off_is_completed() -> None:
    server = start_server()
    space_id = server.create_community("owner", join_mode="approval")
    rooms = channels(server, space_id)

    def contents(server: Server) -> dict[str, Any]:
        return {
            key: {
                kind: {
                    name: value for name, value in event.content.items() if name != ev.CAUSE_FIELD
                }
                for kind, event in server.api.room(room_id).state.items()
            }
            for key, room_id in rooms.items()
        }

    whole = contents(server)
    for room_id in rooms.values():
        server.api.leave_unfinished(room_id)
    restarted = server.restart()
    assert channels(restarted, space_id) == rooms
    assert contents(restarted) == whole


def test_another_server_is_woken_before_the_first_changes_reach_it() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = [space_id, *channels(server, space_id).values()]
    carol, dave, erin = (f"@{name}:hs2.usir.test" for name in ("carol", "dave", "erin"))
    woken = server.api._hs.federation_sender.woken
    assert woken == []
    for user in (carol, dave):  # once is enough
        for room_id in rooms:
            server.api.remote(user, user, room_id, "join")
            server.settle()
    assert [name for name, _ in woken] == ["hs2.usir.test"]

    # Removals that a restart cut off: the server is woken before the first of them.
    server.api.remote(carol, carol, space_id, "leave")
    stored, server = server.api._stored, server.restart()
    server.settle()
    assert [server.api.room(r).membership(carol) for r in rooms] == ["leave"] * 4
    assert server.api._hs.federation_sender.woken == [("hs2.usir.test", stored)]

    # The same when nobody else of that server is left in the space.
    server.api.remote(dave, dave, space_id, "leave")
    stored, server = server.api._stored, server.restart()
    server.settle()
    assert [server.api.room(r).membership(dave) for r in rooms] == ["leave"] * 4
    assert server.api._hs.federation_sender.woken == [("hs2.usir.test", stored)]
    server.api.remote(erin, erin, space_id, "join")
    server.settle()
    assert len(server.api._hs.federation_sender.woken) == 1


def test_a_full_pass_reads_no_member_who_is_in_place(monkeypatch: pytest.MonkeyPatch) -> None:
    server = start_server()
    space_id = server.create_community("owner")
    alice, bob, carol = (member_join(server, space_id, name) for name in ("alice", "bob", "carol"))
    server.settle()
    rooms = channels(server, space_id)
    # Bob left the community, Carol only a channel, and something went wrong for Alice.
    resolve(server.api.update_room_membership(bob, bob, space_id, "leave"))
    resolve(server.api.update_room_membership(carol, carol, rooms["files"], "leave"))
    server.settle()
    resolve(server.api.update_room_membership(SERVICE, alice, rooms["general"], "kick"))
    server.settle()
    read: dict[str, set[str]] = {}
    real_members = server.community.rooms.members

    async def members(room_id: str, *, without: frozenset[str]) -> dict[str, StateEvent]:
        found = await real_members(room_id, without=without)
        read[room_id] = set(found)
        return found

    monkeypatch.setattr(server.community.rooms, "members", members)
    resolve(server.community.reconciler.run_full(space_id))
    assert read == {
        space_id: {alice, bob, carol},
        rooms["general"]: {alice, bob},
        rooms["announcements"]: {bob},
        rooms["files"]: {bob, carol},
    }
    assert server.api.room(rooms["general"]).membership(alice) == "join"
    assert server.api.room(rooms["files"]).membership(carol) == "leave"


def test_a_failed_action_is_tried_again_once_its_delay_is_over() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    general = channels(server, space_id)["general"]
    alice = "@alice:hs1.usir.test"
    server.api.membership_failures.append(
        (
            lambda _s, target, room_id, membership: (
                (target, room_id, membership) == (alice, general, "join")
            ),
            SynapseError(500, "the database went away"),
        )
    )
    member_join(server, space_id, "alice")
    before = server.api.clock.now_ms
    server.settle()  # nothing else happens in the community meanwhile
    assert server.api.room(general).membership(alice) == "join"
    assert server.api.clock.now_ms - before >= RETRY_MIN_MS


def test_a_kick_refused_because_the_member_just_left_counts_as_done(
    caplog: pytest.LogCaptureFixture,
) -> None:
    server = start_server()
    space_id = server.create_community("owner")
    carol = "@carol:hs2.usir.test"
    server.api.remote(carol, carol, space_id, "join")
    server.settle()

    def leaves_first(_sender: str, target: str, room_id: str, membership: str) -> bool:
        # Carol's server deletes its copy of the dissolved community and she leaves
        # just before this server's kick arrives.
        if (target, room_id, membership) != (carol, space_id, "kick"):
            return False
        server.api.remote(carol, carol, space_id, "leave")
        return True

    server.api.membership_failures.append(
        (leaves_first, SynapseError(403, "The target user is not in the room", "M_FORBIDDEN"))
    )
    write(server, OWNER, space_id, ev.DISSOLVED, {"v": 1, "dissolved_ts": server.api.clock.now_ms})
    server.settle()
    row = resolve(server.community.store.space(space_id))
    assert row is not None and row.state == "dissolved"
    assert not [r for r in caplog.records if r.levelname == "WARNING"]


def test_a_failing_pass_is_tried_again_later_and_later(monkeypatch: pytest.MonkeyPatch) -> None:
    server = start_server()
    space_id = server.create_community("owner")
    general = channels(server, space_id)["general"]
    rooms = server.community.rooms
    real_state = rooms.state
    failures = {"left": 3}
    tries: list[int] = []

    async def flaky_state(room_id: str, event_filter: Any = None) -> Any:
        # The limits on joins (``joins``) read the space as well.
        if room_id == space_id and event_filter is not KIND_STATE and failures["left"]:
            failures["left"] -= 1
            tries.append(server.api.clock.now_ms)
            raise RuntimeError("the database went away")
        return await real_state(room_id, event_filter)

    monkeypatch.setattr(rooms, "state", flaky_state)
    alice = member_join(server, space_id, "alice")
    server.settle()
    assert server.api.room(general).membership(alice) == "join"
    gaps = [b - a for a, b in itertools.pairwise(tries)]
    assert gaps == [RETRY_MIN_MS, 2 * RETRY_MIN_MS]


def test_after_a_restart_unfinished_communities_come_first(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    server = start_server()
    quiet = [server.create_community(f"quiet{i}") for i in range(3)]
    busy = server.create_community("busy")
    server.settle()
    assert resolve(server.community.store.pending_spaces()) == []

    class Crash(BaseException):
        pass

    general = channels(server, busy)["general"]
    server.api.membership_failures.append(
        (lambda _s, _t, room_id, membership: (room_id, membership) == (general, "join"), Crash())
    )
    member = member_join(server, busy, "late")
    try:
        server.settle()
    except Crash:
        pass
    else:
        raise AssertionError("the pass should have crashed")
    assert resolve(server.community.store.pending_spaces()) == [busy]

    order: list[str] = []
    run_full = Reconciler.run_full

    async def recorded(self: Reconciler, space_id: str, **options: Any) -> None:
        order.append(space_id)
        await run_full(self, space_id, **options)

    monkeypatch.setattr(Reconciler, "run_full", recorded)
    restarted = server.restart()
    restarted.settle()
    assert order[0] == busy and sorted(order[1:]) == sorted(quiet)
    assert restarted.api.room(general).membership(member) == "join"
    assert resolve(restarted.community.store.pending_spaces()) == []


def test_a_look_at_every_community_leaves_synapse_time_for_its_users(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    server = start_server()
    unfinished, *others = sorted(server.create_community(f"owner{i}") for i in range(4))
    server.settle()
    resolve(server.community.store.set_pending(unfinished, server.api.clock.now_ms))
    clock = server.api.clock
    #: How long each takes. The clock can also be set back meanwhile.
    takes = dict(zip([unfinished, *others], (40, 50, 60_000, -3_600_000), strict=True))
    ends: list[int] = []
    pauses: list[int] = []

    async def slow(self: Reconciler, space_id: str, **options: Any) -> None:
        pauses.extend(clock.now_ms - end for end in ends[-1:])
        clock.advance(takes[space_id])
        ends.append(clock.now_ms)

    monkeypatch.setattr(Reconciler, "run_full", slow)
    # Right after a start: what was left unfinished is not kept waiting, and of the time for
    # the others at least as much goes to the users.
    resolve(server.community.full_passes())
    assert (pauses, clock.now_ms - ends[-1]) == ([0, 50, 10_000], 0)
    # Later nearly all of it does.
    pauses.clear()
    ends.clear()
    takes[others[-1]] = 100
    clock.advance(1_800_000 + 3_600_000)
    server.api.run_looping_call("usir_community_full_pass")
    assert (pauses, clock.now_ms - ends[-1]) == ([0, 950, 10_000], 1900)


def channels_from_db(server: Server, space_id: str) -> dict[str, str]:
    rows = resolve(server.community.store.channels(space_id))
    return {r.key: r.room_id for r in rows if r.listed and r.room_id is not None}


def dissolve(server: Server, space_id: str) -> None:
    write(server, OWNER, space_id, ev.DISSOLVED, {"v": 1, "dissolved_ts": server.api.clock.now_ms})


def test_dissolving_removes_everyone_and_keeps_the_empty_space_for_days() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    alice = member_join(server, space_id, "alice")
    carol = "@carol:hs2.usir.test"
    server.api.remote(carol, carol, space_id, "join")
    server.api.remote(carol, carol, rooms["general"], "join")
    server.settle()
    dissolved: list[str] = []

    async def record(space: str) -> None:
        dissolved.append(space)

    server.module.ctx.hooks.community_dissolved.register("test", record)
    actions = len(server.api.membership_calls)
    dissolve(server, space_id)
    server.settle()
    assert dissolved == [space_id]
    row = resolve(server.community.store.space(space_id))
    assert row is not None and row.state == "dissolved"
    assert resolve(server.community.store.owned_count(OWNER)) == 0
    # Nobody can write in the channels. Only from the space is everyone taken out: from
    # every channel too, that would take hours in a big community.
    assert not any(can_write(server, user, r) for user in (OWNER, alice) for r in rooms.values())
    space = server.api.room(space_id)
    assert space.members() == {SERVICE}
    kicks = [(SERVICE, user, space_id, "kick") for user in (alice, carol, OWNER)]
    assert sorted(server.api.membership_calls[actions:]) == kicks
    with pytest.raises(SynapseError):
        resolve(server.api.update_room_membership(alice, alice, space_id, "join"))

    # The channels go once the phones that are syncing have heard; the space, with the
    # marker and the removals, waits for those that are off.
    server = server.restart()
    server.settle()
    # And for carol's server, if that is off: it asks what came before she was taken out.
    assert resolve(server.community.of_community(space_id))
    assert delete_ended(server, 9 * MINUTE) == []
    assert set(delete_ended(server, MINUTE)) == set(rooms.values())
    assert ev.DISSOLVED in {event_type for event_type, _ in server.api.room(space_id).state}
    assert delete_ended(server, 6 * DAY) == []
    assert delete_ended(server, DAY) == [space_id]
    assert delete_ended(server, 10 * MINUTE) == []
    assert resolve(server.community.store.ended_rooms(2**60, 2**60)) == []
    # Whoever asks is still told.
    row = resolve(server.community.store.space(space_id))
    assert row is not None and row.state == "dissolved"


def test_a_server_may_keep_the_space_of_a_dissolved_community_no_longer_than_its_channels() -> None:
    server = start_server(**{"community.dissolved_days": 0})
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    dissolve(server, space_id)
    server.settle()
    assert delete_ended(server, 9 * MINUTE) == []
    assert set(delete_ended(server, MINUTE)) == {space_id, *rooms.values()}


def test_a_dissolution_goes_on_until_nobody_can_write() -> None:
    server = start_server()
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    alice = member_join(server, space_id, "alice")
    server.settle()
    no_space = NoSpace(server, (rooms["general"], plan.PL))
    dissolve(server, space_id)
    server.api.advance(server.community.reconciler.debounce_ms)
    assert [key for key in rooms if can_write(server, alice, rooms[key])] == ["general"]
    assert server.api.room(space_id).members() == {SERVICE}
    row = resolve(server.community.store.space(space_id))
    assert row is not None and row.state == "dissolving"
    no_space.which.clear()
    server.settle(horizon_ms=RETRY_MIN_MS)
    assert not can_write(server, alice, rooms["general"])
    row = resolve(server.community.store.space(space_id))
    assert row is not None and row.state == "dissolved"


def test_a_dissolution_goes_on_until_everyone_is_out_of_the_space() -> None:
    server = start_server(**{"community.dissolved_days": 0})
    space_id = server.create_community("owner")
    rooms = channels(server, space_id)
    alice = member_join(server, space_id, "alice")
    server.settle()
    fails = refuse_kick(server, alice, space_id)
    dissolve(server, space_id)
    server.api.advance(MINUTE)
    row = resolve(server.community.store.space(space_id))
    assert row is not None and row.state == "dissolving"
    assert server.api.room(space_id).members() == {SERVICE, alice}
    # The channels do not wait for that.
    assert set(delete_ended(server, 10 * MINUTE)) == set(rooms.values())
    fails["on"] = False
    server.settle(horizon_ms=60 * MINUTE)  # a retry waits an hour at most
    row = resolve(server.community.store.space(space_id))
    assert row is not None and row.state == "dissolved"
    assert server.api.room(space_id).members() == {SERVICE}
    assert delete_ended(server, 10 * MINUTE) == [space_id]
