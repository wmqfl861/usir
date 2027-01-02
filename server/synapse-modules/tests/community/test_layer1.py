# SPDX-License-Identifier: AGPL-3.0-only
"""Layer 1: check_event_allowed refuses invalid writes of this server's users."""

from __future__ import annotations

import pytest
from synapse.module_api.errors import SynapseError
from test_reconciler import OWNER, channels, longest_names, member_join, settings, write
from wp2_fakes import Server, start_server

from usir_synapse.common.testing import resolve
from usir_synapse.community import events as ev
from usir_synapse.community import plan


def refused(
    server: Server, sender: str, space_id: str, event_type: str, content: dict, state_key: str = ""
) -> SynapseError:
    with pytest.raises(SynapseError) as raised:
        write(server, sender, space_id, event_type, content, state_key)
    return raised.value


@pytest.fixture
def community() -> tuple[Server, str]:
    server = start_server()
    return server, server.create_community("owner")


def test_malformed_content_is_refused_with_the_event_type(community: tuple[Server, str]) -> None:
    server, space_id = community
    error = refused(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": ["nobody"]})
    assert error.code == 403 and error.errcode == "USIR_COMMUNITY_INVALID_STATE"
    assert error.error_dict(None)["event_type"] == ev.ROLES


def test_admins_cannot_write_owner_settings(community: tuple[Server, str]) -> None:
    server, space_id = community
    admin = member_join(server, space_id, "admin")
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [admin]})
    error = refused(server, admin, space_id, ev.CHANNELS, {"v": 1, "channels": []})
    assert error.errcode == "USIR_COMMUNITY_INVALID_STATE"


def test_mutes_of_the_owner_or_an_admin_are_refused(community: tuple[Server, str]) -> None:
    server, space_id = community
    admin = member_join(server, space_id, "admin")
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [admin]})
    until = server.api.clock.now_ms + 60_000
    for target in (OWNER, admin):
        error = refused(
            server,
            admin if target == OWNER else OWNER,
            space_id,
            ev.MUTE,
            {"v": 1, "until_ts": until},
            ev.mute_state_key(target),
        )
        assert error.errcode == "USIR_COMMUNITY_INVALID_MUTE_TARGET"


def test_only_so_many_members_are_muted_at_the_same_time() -> None:
    server = start_server(**{"community.max_muted": 2})
    space_id = server.create_community("owner")
    ann, bea, cat = (member_join(server, space_id, name) for name in ("ann", "bea", "cat"))
    now = server.api.clock.now_ms

    def mute(user: str, minutes: int) -> tuple[dict, str]:
        return {"v": 1, "until_ts": now + minutes * 60_000}, ev.mute_state_key(user)

    write(server, OWNER, space_id, ev.MUTE, *mute(ann, 10))
    write(server, OWNER, space_id, ev.MUTE, *mute(bea, 60))
    error = refused(server, OWNER, space_id, ev.MUTE, *mute(cat, 60))
    assert error.errcode == "USIR_COMMUNITY_LIMIT_EXCEEDED"
    assert error.error_dict(None)["limit"] == "muted_members"
    assert error.error_dict(None)["max"] == 2
    # Those two can be muted for longer, and one that is over at once mutes nobody.
    write(server, OWNER, space_id, ev.MUTE, *mute(ann, 20))
    write(server, OWNER, space_id, ev.MUTE, *mute(cat, -1))
    write(server, OWNER, space_id, ev.MUTE, {}, ev.mute_state_key(bea))
    write(server, OWNER, space_id, ev.MUTE, *mute(cat, 60))
    refused(server, OWNER, space_id, ev.MUTE, *mute(bea, 60))
    server.api.advance(20 * 60_000 + 1)
    write(server, OWNER, space_id, ev.MUTE, *mute(bea, 60))
    # An admin is not muted: there is room for another.
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [cat]})
    write(server, OWNER, space_id, ev.MUTE, *mute(ann, 60))


def test_no_more_are_appointed_or_muted_than_an_event_can_list() -> None:
    server = start_server(**{"community.max_muted": 1000})
    space_id = server.create_community("owner")
    people = longest_names(300)
    for user in people[:240]:
        server.api.remote(user, user, space_id, "join")
    error = refused(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": people[:240]})
    assert error.errcode == "USIR_COMMUNITY_LIMIT_EXCEEDED"
    assert error.error_dict(None)["limit"] == "admins"
    fit = error.error_dict(None)["max"]
    assert 220 < fit < 240
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": people[:fit]})
    server.settle()
    until = {"v": 1, "until_ts": server.api.clock.now_ms + 3_600_000}
    error = refused(server, OWNER, space_id, ev.MUTE, until, ev.mute_state_key(people[-1]))
    assert error.error_dict(None)["limit"] == "muted_members"
    assert error.error_dict(None)["max"] == 0
    # Fewer admins are always possible, and make room for a mute.
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": people[1:fit]})
    write(server, OWNER, space_id, ev.MUTE, until, ev.mute_state_key(people[-1]))
    server.settle()
    levels = server.api.room(channels(server, space_id)["general"]).content(plan.PL)["users"]
    assert levels == {OWNER: 90, **dict.fromkeys(people[1:fit], 50), people[-1]: -1}


def test_an_encrypted_community_cannot_become_open_again(community: tuple[Server, str]) -> None:
    server, space_id = community
    write(server, OWNER, space_id, ev.SETTINGS, settings(server, space_id, join_mode="approval"))
    server.settle()
    error = refused(
        server, OWNER, space_id, ev.SETTINGS, settings(server, space_id, join_mode="open")
    )
    assert error.errcode == "USIR_COMMUNITY_UNSUPPORTED_CHANGE"
    # Even straight after the switch, before the reconciler ran (the space shows it).
    server2 = start_server()
    space2 = server2.create_community("owner")
    write(server2, OWNER, space2, ev.SETTINGS, settings(server2, space2, join_mode="invite"))
    error = refused(
        server2, OWNER, space2, ev.SETTINGS, settings(server2, space2, join_mode="open")
    )
    assert error.errcode == "USIR_COMMUNITY_UNSUPPORTED_CHANGE"


def test_ownership_goes_only_to_members_of_this_server(community: tuple[Server, str]) -> None:
    server, space_id = community
    remote = "@rita:hs2.usir.test"
    server.api.remote(remote, remote, space_id, "join")
    for target in (remote, "@stranger:hs1.usir.test"):
        error = refused(
            server, OWNER, space_id, ev.SETTINGS, settings(server, space_id, owner=target)
        )
        assert error.errcode == "USIR_COMMUNITY_UNSUPPORTED_CHANGE"


def test_too_many_channels_and_a_retention_out_of_range_exceed_limits(
    community: tuple[Server, str],
) -> None:
    server, space_id = community
    current = server.api.room(space_id).content(ev.CHANNELS)["channels"]
    extra = [
        {"key": f"c{i}", "name": f"频道{i}", "kind": "chat", "order": 10 + i} for i in range(28)
    ]
    error = refused(server, OWNER, space_id, ev.CHANNELS, {"v": 1, "channels": [*current, *extra]})
    assert error.errcode == "USIR_COMMUNITY_LIMIT_EXCEEDED"
    assert error.error_dict(None)["max"] == 30
    error = refused(
        server, OWNER, space_id, ev.SETTINGS, settings(server, space_id, retention_days=3)
    )
    assert error.errcode == "USIR_COMMUNITY_LIMIT_EXCEEDED"


def test_the_fixed_channels_stay(community: tuple[Server, str]) -> None:
    server, space_id = community
    current = server.api.room(space_id).content(ev.CHANNELS)["channels"]
    without_files = [c for c in current if c["kind"] != "files"]
    error = refused(server, OWNER, space_id, ev.CHANNELS, {"v": 1, "channels": without_files})
    assert error.errcode == "USIR_COMMUNITY_UNSUPPORTED_CHANGE"
    retyped = [{**c, "kind": "announcement"} if c["key"] == "general" else c for c in current]
    error = refused(server, OWNER, space_id, ev.CHANNELS, {"v": 1, "channels": retyped})
    assert error.errcode == "USIR_COMMUNITY_UNSUPPORTED_CHANGE"
    renamed = [{**c, "name": "公告栏"} if c["kind"] == "announcement" else c for c in current]
    write(server, OWNER, space_id, ev.CHANNELS, {"v": 1, "channels": renamed})
    server.settle()
    room = server.api.room(channels(server, space_id)["announcements"])
    assert room.content(plan.NAME) == {"name": "公告栏"}


def test_the_owner_cannot_leave_but_members_can(community: tuple[Server, str]) -> None:
    server, space_id = community
    with pytest.raises(SynapseError) as raised:
        resolve(server.api.update_room_membership(OWNER, OWNER, space_id, "leave"))
    assert raised.value.errcode == "USIR_COMMUNITY_UNSUPPORTED_CHANGE"
    alice = member_join(server, space_id, "alice")
    resolve(server.api.update_room_membership(alice, alice, space_id, "leave"))


def test_a_frozen_community_takes_no_change_but_its_end(community: tuple[Server, str]) -> None:
    server, space_id = community
    admin = member_join(server, space_id, "admin")
    write(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [admin]})
    now = server.api.clock.now_ms
    frozen, released = ev.Frozen(now + 7 * ev.DAY_MS).content(), ev.NOT_FROZEN.content()
    # Only the service account freezes a community, on behalf of the operator, or ends that.
    for someone in (OWNER, admin):
        error = refused(server, someone, space_id, ev.FROZEN, frozen)
        assert (error.code, error.errcode) == (403, "USIR_COMMUNITY_INVALID_STATE")
    resolve(server.module.ctx.hooks.freeze_community(space_id, now + 7 * ev.DAY_MS))
    # Before the reconciler has taken anybody's rights: the space says so already.
    changes: list[tuple[str, str, dict, str]] = [
        (OWNER, ev.FROZEN, released, "USIR_COMMUNITY_INVALID_STATE"),
        (OWNER, ev.ROLES, {"v": 1, "admins": []}, "USIR_COMMUNITY_UNSUPPORTED_CHANGE"),
        (
            OWNER,
            ev.SETTINGS,
            settings(server, space_id, owner=admin),
            "USIR_COMMUNITY_UNSUPPORTED_CHANGE",
        ),
        (admin, ev.MUTE_ALL, {"v": 1, "enabled": True}, "USIR_COMMUNITY_UNSUPPORTED_CHANGE"),
        (admin, ev.DISSOLVED, {"v": 1, "dissolved_ts": now}, "USIR_COMMUNITY_INVALID_STATE"),
    ]
    for sender, event_type, content, errcode in changes:
        assert refused(server, sender, space_id, event_type, content).errcode == errcode
    server.settle()
    assert server.api.room(space_id).content(ev.ROLES) == {"v": 1, "admins": [admin]}
    write(server, OWNER, space_id, ev.DISSOLVED, {"v": 1, "dissolved_ts": now})


def test_channel_invitations_only_for_people_the_space_has(community: tuple[Server, str]) -> None:
    server, space_id = community
    general = channels(server, space_id)["general"]
    with pytest.raises(SynapseError) as raised:
        resolve(
            server.api.update_room_membership(OWNER, "@outsider:hs2.usir.test", general, "invite")
        )
    assert raised.value.errcode == "M_FORBIDDEN"
    resolve(server.api.update_room_membership(OWNER, "@guest:hs2.usir.test", space_id, "invite"))
    resolve(server.api.update_room_membership(OWNER, "@guest:hs2.usir.test", general, "invite"))


def test_listing_an_invite_only_community_is_refused(community: tuple[Server, str]) -> None:
    server, space_id = community
    listing = {"v": 1, "listed": True, "category": "books", "tags": ["读书"], "lang": "zh"}
    write(server, OWNER, space_id, ev.LISTING, listing)
    error = refused(
        server, OWNER, space_id, ev.SETTINGS, settings(server, space_id, join_mode="invite")
    )
    assert error.errcode == "USIR_COMMUNITY_UNSUPPORTED_CHANGE"


def test_an_invite_only_community_is_not_listed(community: tuple[Server, str]) -> None:
    server, space_id = community
    write(server, OWNER, space_id, ev.SETTINGS, settings(server, space_id, join_mode="invite"))
    listing = {"v": 1, "listed": True, "category": "books", "tags": ["读书"], "lang": "zh"}
    error = refused(server, OWNER, space_id, ev.LISTING, listing)
    assert (error.code, error.errcode) == (403, "USIR_COMMUNITY_UNSUPPORTED_CHANGE")
    write(server, OWNER, space_id, ev.LISTING, {**listing, "listed": False})


def test_who_cannot_be_an_admin_or_the_owner(community: tuple[Server, str]) -> None:
    server, space_id = community
    service, guest = server.module.ctx.service.user_id, "@guest:hs2.usir.test"
    resolve(server.api.update_room_membership(OWNER, guest, space_id, "invite"))
    for nobody in (OWNER, service, guest, "@stranger:hs1.usir.test"):
        error = refused(server, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [nobody]})
        assert error.errcode == "USIR_COMMUNITY_UNSUPPORTED_CHANGE"
    to_service = settings(server, space_id, owner=service)
    error = refused(server, OWNER, space_id, ev.SETTINGS, to_service)
    assert error.errcode == "USIR_COMMUNITY_UNSUPPORTED_CHANGE"


def test_two_channels_never_have_the_same_key(community: tuple[Server, str]) -> None:
    server, space_id = community
    current = server.api.room(space_id).content(ev.CHANNELS)["channels"]
    books = {"key": "books", "name": "书", "kind": "chat", "order": 10}
    twice = [*current, books, {**books, "name": "又是书", "order": 11}]
    error = refused(server, OWNER, space_id, ev.CHANNELS, {"v": 1, "channels": twice})
    assert error.errcode == "USIR_COMMUNITY_INVALID_STATE"


def test_a_dissolved_community_takes_no_change(community: tuple[Server, str]) -> None:
    server, space_id = community
    now = server.api.clock.now_ms
    write(server, OWNER, space_id, ev.DISSOLVED, {"v": 1, "dissolved_ts": now})
    # Before the reconciler has taken anybody's rights: the space says so already.
    for event_type, content in (
        (ev.SETTINGS, settings(server, space_id, retention_days=30)),
        (ev.ROLES, {"v": 1, "admins": []}),
        (ev.MUTE_ALL, {"v": 1, "enabled": True}),
        (ev.DISSOLVED, {"v": 1, "dissolved_ts": now + 1}),
    ):
        error = refused(server, OWNER, space_id, event_type, content)
        assert error.errcode == "USIR_COMMUNITY_UNSUPPORTED_CHANGE"


def test_what_was_said_before_somebody_came_is_hidden_from_them_only_in_the_chats(
    community: tuple[Server, str],
) -> None:
    server, space_id = community

    def who_sees() -> dict[str, str]:
        return {
            key: server.api.room(room_id).content(plan.HISTORY)["history_visibility"]
            for key, room_id in channels(server, space_id).items()
        }

    shared = dict.fromkeys(("announcements", "files", "general"), "shared")
    assert who_sees() == shared
    for visible, chat in ((False, "joined"), (True, "shared")):
        changed = settings(server, space_id, history_visible=visible)
        write(server, OWNER, space_id, ev.SETTINGS, changed)
        server.settle()
        assert who_sees() == {**shared, "general": chat}


def test_a_listing_takes_only_a_category_key_of_the_directory(
    community: tuple[Server, str],
) -> None:
    server, space_id = community
    listing = {"v": 1, "listed": True, "category": "Board Games", "tags": ["桌游"], "lang": "zh"}
    error = refused(server, OWNER, space_id, ev.LISTING, listing)
    assert (error.code, error.errcode) == (403, "USIR_COMMUNITY_INVALID_STATE")
    write(server, OWNER, space_id, ev.LISTING, {**listing, "category": "board_games"})


@pytest.mark.parametrize("checked", [True, False])
def test_communities_of_other_servers_are_checked_unless_switched_off(checked: bool) -> None:
    hs1 = start_server()
    space_id = hs1.create_community("owner")
    rita = "@rita:hs2.usir.test"
    hs1.api.remote(rita, rita, space_id, "join")
    write(hs1, OWNER, space_id, ev.ROLES, {"v": 1, "admins": [rita]})
    hs1.settle()
    # hs2 holds a copy of the space, as federation gives it one.
    hs2 = start_server("hs2.usir.test", **{"community.check_other_servers": checked})
    hs2.api.copy_rooms(hs1.api, [space_id])
    hs2.api.login("rita")
    mute = {"v": 1, "until_ts": hs2.api.clock.now_ms + 60_000}
    if checked:
        error = refused(hs2, rita, space_id, ev.MUTE, mute, ev.mute_state_key(OWNER))
        assert error.errcode == "USIR_COMMUNITY_INVALID_MUTE_TARGET"
    else:
        write(hs2, rita, space_id, ev.MUTE, mute, ev.mute_state_key(OWNER))
        assert hs2.api.room(space_id).content(ev.MUTE, ev.mute_state_key(OWNER)) == mute
