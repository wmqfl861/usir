# SPDX-License-Identifier: AGPL-3.0-only
"""Communities across the two development servers.

The community lives on hs1; members and an admin come from hs2. Covers the parts of
WP2's acceptance criteria 3, 4, 7, 12 and 13 that need a second server: members of
the other server joining, being removed, banned and muted; an admin of the other
server muting a member here; applications from the other server, turned down on one
server and accepted on the other, and an applicant whose server has nobody in the
space hearing of the refusal; and invalid writes from a server that does not check
them, which the community's own server must ignore, record and undo.
"""

from __future__ import annotations

import time
from concurrent.futures import ThreadPoolExecutor
from typing import Any

import pytest

from harness import (
    CHANNELS,
    CREATE,
    MEMBER,
    MUTE,
    MUTE_ALL,
    PL,
    ROLES,
    SETTINGS,
    Homeserver,
    User,
    WriteLock,
    back_up,
    bring_back,
    compose,
    devices,
    invitations,
    new_device,
    now_ms,
    q,
    sql,
    timed,
    unanswering,
    wait_for,
)

# How long a test waits for the reconciler and federation to settle.
SETTLE_S = 60


def community(hs1: Homeserver, stamp: str, **fields: Any) -> tuple[User, str, dict[str, str]]:
    owner = hs1.login(f"owner{stamp}")
    space_id = owner.create_community(**fields)
    return owner, space_id, owner.channels(space_id)


def join_everything(user: User, space_id: str, channels: dict[str, str], via: str) -> None:
    """What the app does for a member of another server in an unencrypted community."""
    status, body = user.join(space_id, via)
    assert status == 200, body
    for room_id in channels.values():
        status, body = user.join(room_id, via)
        assert status == 200, body


def memberships(viewer: User, rooms: dict[str, str], user_id: str) -> set[str | None]:
    return {viewer.membership(room_id, user_id) for room_id in rooms.values()}


def level(viewer: User, room_id: str, user_id: str) -> int | None:
    power = viewer.content(room_id, PL) or {}
    value = power.get("users", {}).get(user_id)
    return None if value is None else int(value)


def appoint(owner: User, space_id: str, *admins: User) -> None:
    status, body = owner.put_state(
        space_id, ROLES, "", {"v": 1, "admins": [a.user_id for a in admins]}
    )
    assert status == 200, body


def rejected(owner: User, space_id: str, event_id: str) -> dict[str, Any] | None:
    status = owner.status(space_id) or {}
    for entry in status.get("rejected", []):
        if entry["event_id"] == event_id:
            return dict(entry)
    return None


def test_members_of_the_other_server_follow_the_space(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner, space_id, channels = community(hs1, stamp)
    rita = hs2.login(f"rita{stamp}")
    join_everything(rita, space_id, channels, hs1.name)
    assert memberships(owner, channels, rita.user_id) == {"join"}
    # The community's own account stands for her, or it had invited her by then: nobody can
    # take its power away.
    joins = [rita.content(room_id, MEMBER, rita.user_id) for room_id in channels.values()]
    stands = {join.get("join_authorised_via_users_server") for join in joins}
    assert stands <= {None, f"@usir-service:{hs1.name}"}
    # Her server shows the creation events as they are: the app checks them against the
    # room IDs to know which rooms are channels of this community.
    for room_id in (space_id, *channels.values()):
        here, there = (
            {
                k: user.state(room_id)[(CREATE, "")][k]
                for k in ("content", "sender", "origin_server_ts")
            }
            for user in (owner, rita)
        )
        assert there == here
        assert there["content"]["org.usir.origin"].get("space_id", space_id) == space_id

    # Removed from the space: removed from every channel by the service account.
    assert owner.act(space_id, "kick", rita.user_id)[0] == 200
    wait_for(
        "rita out of every channel",
        lambda: memberships(owner, channels, rita.user_id) == {"leave"},
        SETTLE_S,
    )
    # Back, then banned: banned everywhere; unbanned: free to come back everywhere.
    join_everything(rita, space_id, channels, hs1.name)
    assert owner.act(space_id, "ban", rita.user_id)[0] == 200
    wait_for(
        "rita banned in every channel",
        lambda: memberships(owner, channels, rita.user_id) == {"ban"},
        SETTLE_S,
    )
    assert owner.act(space_id, "unban", rita.user_id)[0] == 200
    wait_for(
        "rita unbanned in every channel",
        lambda: memberships(owner, channels, rita.user_id) == {"leave"},
        SETTLE_S,
    )
    join_everything(rita, space_id, channels, hs1.name)


def test_an_invited_member_of_the_other_server_joins_without_the_first_servers_help(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner, space_id, channels = community(hs1, stamp)
    rita, ruth = (hs2.login(f"{name}{stamp}") for name in ("rita", "ruth"))
    join_everything(rita, space_id, channels, hs1.name)
    assert ruth.join(space_id, hs1.name)[0] == 200
    wait_for(
        "ruth's invitations on her own server",
        lambda: memberships(rita, channels, ruth.user_id) == {"invite"},
        SETTLE_S,
    )
    for room_id in channels.values():
        status, body = ruth.join(room_id)
        assert status == 200, body
        # Set in a join that the community's server had to let through and sign.
        joined = rita.content(room_id, MEMBER, ruth.user_id)
        assert joined["membership"] == "join"
        assert "join_authorised_via_users_server" not in joined
    wait_for(
        "ruth in every channel on hs1",
        lambda: memberships(owner, channels, ruth.user_id) == {"join"},
        SETTLE_S,
    )


def test_whoever_accepts_an_invitation_at_once_waits_for_it_on_their_own_server(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    """ruth hears that she is invited when hs2 signs the invitation. hs1 stores it and sends
    it to the room only after that, which is made to take a second here. Her join waits for
    it, instead of having hs1 let her in (usir_synapse/community/crossings.py)."""
    owner, space_id, channels = community(hs1, stamp, join_mode="approval")
    general = channels["general"]
    rita, ruth = (hs2.login(f"{name}{stamp}") for name in ("rita", "ruth"))
    for user, room_id in ((rita, space_id), (rita, general), (ruth, space_id)):
        assert owner.act(room_id, "invite", user.user_id)[0] == 200
        status, body = user.join(room_id, hs1.name)
        assert status == 200, body
    partial = f"SELECT count(*) FROM partial_state_rooms WHERE room_id = '{general}'"
    wait_for("hs2 to know the channel", lambda: int(sql(hs2, partial)) == 0, SETTLE_S)

    with ThreadPoolExecutor(2) as pool, WriteLock(hs1, "events") as storing:
        inviting = pool.submit(owner.act, general, "invite", ruth.user_id)
        wait_for("ruth to hear of it", lambda: general in invitations(ruth), SETTLE_S)
        joining = pool.submit(ruth.join, general, hs1.name)
        time.sleep(1)
        assert not inviting.done() and not joining.done()
        storing.release()
        assert inviting.result()[0] == 200
        status, body = joining.result()
        assert status == 200, body
    assert ruth.membership(general, ruth.user_id) == "join"
    # The first one of hs2 had to ask hs1, which takes many seconds in a room of thousands.
    asked = compose("logs", "--since", "3m", hs2.service).stdout
    asks = [f"/make_join/{q(general)}/{q(user.user_id)}" in asked for user in (rita, ruth)]
    assert asks == [True, False]


def test_a_removal_right_after_joining_everything_at_once_reaches_the_other_server(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    """The invitations to the channels and rita's own joins of them are on their way at the
    same time. If they crossed, hs2 would miss a part of the history, refuse the removal
    because of it, and keep her in the channel for good."""
    owner, space_id, _ = community(hs1, stamp)
    listing = owner.content(space_id, CHANNELS)
    listing["channels"] += [
        {"key": f"c{n}", "name": f"频道{n}", "kind": "chat", "order": 3 + n} for n in range(5)
    ]
    status, body = owner.put_state(space_id, CHANNELS, "", listing)
    assert status == 200, body
    channels = owner.channels(space_id, count=8, timeout_s=SETTLE_S)
    rita = hs2.login(f"rita{stamp}")
    assert rita.join(space_id, hs1.name)[0] == 200
    wait_for("her first invitation", lambda: invitations(rita) or None, SETTLE_S)
    with ThreadPoolExecutor(len(channels)) as pool:
        joins = [pool.submit(rita.join, room_id, hs1.name) for room_id in channels.values()]
        for join in joins:
            status, body = join.result()
            assert status == 200, body
    assert owner.act(space_id, "kick", rita.user_id)[0] == 200
    wait_for("rita out of everything on hs2", lambda: not rita.joined_rooms(), SETTLE_S)
    assert memberships(owner, channels, rita.user_id) == {"leave"}


def test_a_message_sent_while_a_channel_is_completed_does_not_wait_for_the_next(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    """After a join on hs1, hs2 fetches the rest of the channel's state in the background.
    Storing it takes seconds in a big community, and is made to take as long here. What
    rita writes in another channel meanwhile must not stay on hs2 until something else
    happens there (usir_synapse/community/held_back.py)."""
    owner, space_id, channels = community(hs1, stamp)
    joined, joining = channels["general"], channels["announcements"]
    rita = hs2.login(f"rita{stamp}")
    assert rita.join(space_id, hs1.name)[0] == 200
    wait_for("her invitations", lambda: set(channels.values()) <= invitations(rita), SETTLE_S)
    assert rita.join(joined, hs1.name)[0] == 200
    partial = "SELECT count(*) FROM partial_state_rooms WHERE room_id IN"
    known = f"{partial} ('{space_id}', '{joined}')"
    wait_for("hs2 to know both rooms", lambda: int(sql(hs2, known)) == 0, SETTLE_S)

    with WriteLock(hs2, "un_partial_stated_event_stream") as fetching:
        assert rita.join(joining, hs1.name)[0] == 200
        with WriteLock(hs2, "current_state_events") as storing:
            fetching.release()
            wait_for("hs2 to store the state", storing.awaited, SETTLE_S)
            status, sent = rita.send_text(joined, "收到了吗")
            assert status == 200, sent
    path = f"/_matrix/client/v3/rooms/{q(joined)}/event/{q(sent['event_id'])}"
    wait_for("her message on hs1", lambda: owner.call("GET", path)[0] == 200, 10)


def test_an_admin_mutes_a_member_of_the_other_server_until_the_mute_ends(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner, space_id, channels = community(hs1, stamp)
    adam = hs1.login(f"adam{stamp}")
    assert adam.join(space_id)[0] == 200
    appoint(owner, space_id, adam)
    rita = hs2.login(f"rita{stamp}")
    join_everything(rita, space_id, channels, hs1.name)
    general = channels["general"]
    assert rita.send_text(general, "你好")[0] == 200

    until = now_ms() + 20_000
    status, body = adam.put_state(space_id, MUTE, rita.state_key, {"v": 1, "until_ts": until})
    assert status == 200, body
    wait_for(
        "the mute in every channel",
        lambda: all(level(owner, r, rita.user_id) == -1 for r in channels.values()),
        SETTLE_S,
    )
    # hs2 refuses rita's messages once the new power levels reached it.
    wait_for("rita silenced", lambda: rita.send_text(general, "还在吗")[0] == 403, SETTLE_S)
    # The mute ends by itself.
    wait_for(
        "the mute lifted everywhere",
        lambda: all(level(owner, r, rita.user_id) is None for r in channels.values()),
        SETTLE_S,
    )
    wait_for("rita heard again", lambda: rita.send_text(general, "回来了")[0] == 200, SETTLE_S)


def test_muting_everyone_leaves_the_owner_and_admins_their_voice(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner, space_id, channels = community(hs1, stamp)
    rita = hs2.login(f"rita{stamp}")
    join_everything(rita, space_id, channels, hs1.name)
    wait_for("the founder in general", lambda: channels["general"] in owner.joined_rooms())
    general = channels["general"]
    status, body = owner.put_state(space_id, MUTE_ALL, "", {"v": 1, "enabled": True})
    assert status == 200, body
    wait_for("rita silenced", lambda: rita.send_text(general, "大家好")[0] == 403, SETTLE_S)
    assert owner.send_text(general, "全员禁言中")[0] == 200
    status, body = owner.put_state(space_id, MUTE_ALL, "", {"v": 1, "enabled": False})
    assert status == 200, body
    wait_for("rita heard again", lambda: rita.send_text(general, "解除了")[0] == 200, SETTLE_S)


def test_an_admin_of_the_other_server_mutes_a_member_here(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner, space_id, channels = community(hs1, stamp)
    rita = hs2.login(f"rita{stamp}")
    join_everything(rita, space_id, channels, hs1.name)
    appoint(owner, space_id, rita)
    wait_for("rita's admin level on hs2", lambda: level(rita, space_id, rita.user_id) == 50)
    alice = hs1.login(f"alice{stamp}")
    assert alice.join(space_id)[0] == 200
    wait_for("alice in general", lambda: channels["general"] in alice.joined_rooms(), SETTLE_S)

    until = now_ms() + 3_600_000
    status, body = rita.put_state(space_id, MUTE, alice.state_key, {"v": 1, "until_ts": until})
    assert status == 200, body
    wait_for(
        "alice muted in every channel",
        lambda: all(level(owner, r, alice.user_id) == -1 for r in channels.values()),
        SETTLE_S,
    )
    assert alice.send_text(channels["general"], "我被禁言了吗")[0] == 403

    # hs2 checks its own users' writes into hs1's community too: a mute of the owner
    # is refused there, with the code the app shows.
    status, body = rita.put_state(space_id, MUTE, owner.state_key, {"v": 1, "until_ts": until})
    assert status == 403, body
    assert body["errcode"] == "USIR_COMMUNITY_INVALID_MUTE_TARGET"


def test_a_new_channel_invites_the_members_of_the_other_server(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner, space_id, channels = community(hs1, stamp)
    rita = hs2.login(f"rita{stamp}")
    join_everything(rita, space_id, channels, hs1.name)
    alice = hs1.login(f"alice{stamp}")
    assert alice.join(space_id)[0] == 200
    listing = owner.content(space_id, CHANNELS)
    listing["channels"].append({"key": "events", "name": "活动", "kind": "chat", "order": 3})
    status, body = owner.put_state(space_id, CHANNELS, "", listing)
    assert status == 200, body
    rooms = owner.channels(space_id, count=4, timeout_s=SETTLE_S)
    events = rooms["events"]
    # Members here are joined; members of the other server get an invitation.
    wait_for("alice in the new channel", lambda: events in alice.joined_rooms(), SETTLE_S)
    wait_for("rita invited", lambda: owner.membership(events, rita.user_id) == "invite", SETTLE_S)
    assert rita.join(events, hs1.name)[0] == 200


def test_a_server_that_answers_no_invitation_does_not_delay_a_removal(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner, space_id, channels = community(hs1, stamp)
    rita = hs2.login(f"rita{stamp}")
    join_everything(rita, space_id, channels, hs1.name)
    bob = hs1.login(f"bob{stamp}")
    assert bob.join(space_id)[0] == 200
    wait_for(
        "bob in the channels",
        lambda: memberships(owner, channels, bob.user_id) == {"join"},
        SETTLE_S,
    )
    listing = owner.content(space_id, CHANNELS)
    listing["channels"].append({"key": "events", "name": "活动", "kind": "chat", "order": 3})
    with unanswering(hs2):
        status, body = owner.put_state(space_id, CHANNELS, "", listing)
        assert status == 200, body
        rooms = owner.channels(space_id, count=4, timeout_s=SETTLE_S)
        events = rooms["events"]
        wait_for(
            "bob in the new channel",
            lambda: owner.membership(events, bob.user_id) == "join",
            SETTLE_S,
        )
        time.sleep(1)  # rita is next: her server is asked to sign the invitation
        assert owner.act(space_id, "ban", bob.user_id)[0] == 200
        took = timed(
            "bob banned from all channels",
            lambda: memberships(owner, rooms, bob.user_id) == {"ban"},
        )
        # Synapse alone would wait for the other server for up to four times a minute.
        assert took < 20
    wait_for("rita invited", lambda: events in invitations(rita), SETTLE_S)
    assert rita.join(events, hs1.name)[0] == 200


def test_approval_encrypts_and_leaves_the_channel_invitations_to_the_app(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner, space_id, channels = community(hs1, stamp)
    settings = owner.content(space_id, SETTINGS)
    status, body = owner.put_state(space_id, SETTINGS, "", {**settings, "join_mode": "approval"})
    assert status == 200, body
    wait_for(
        "every channel encrypted",
        lambda: all(owner.content(r, "m.room.encryption") for r in channels.values()),
        SETTLE_S,
    )
    assert owner.content(space_id, "m.room.join_rules")["join_rule"] == "knock"
    # Back to open is refused: an encrypted community stays encrypted.
    status, body = owner.put_state(space_id, SETTINGS, "", {**settings, "join_mode": "open"})
    assert status == 403, body
    assert body["errcode"] == "USIR_COMMUNITY_UNSUPPORTED_CHANGE"

    rita = hs2.login(f"rita{stamp}")
    status, body = rita.knock(space_id, hs1.name)
    assert status == 200, body
    wait_for("the knock on hs1", lambda: owner.membership(space_id, rita.user_id) == "knock")
    assert owner.act(space_id, "invite", rita.user_id)[0] == 200  # approved
    wait_for("the invitation on hs2", lambda: rita.join(space_id, hs1.name)[0] == 200, SETTLE_S)

    def waiting() -> set[str] | None:
        status = owner.status(space_id) or {}
        for entry in status.get("pending_invites", []):
            if entry["user_id"] == rita.user_id:
                return set(entry["channels"])
        return None

    assert wait_for("rita on the waiting list", waiting, SETTLE_S) == set(channels)
    # The app of the approver invites rita to one channel (and hands over the keys).
    assert owner.act(channels["announcements"], "invite", rita.user_id)[0] == 200
    wait_for(
        "the invitation to announcements",
        lambda: rita.join(channels["announcements"], hs1.name)[0] == 200,
        SETTLE_S,
    )
    wait_for(
        "announcements off the waiting list",
        lambda: waiting() == {"general", "files"},
        SETTLE_S,
    )


def test_whoever_comes_from_the_other_server_has_their_devices_asked_for_anew(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    """hs1 tells hs2 of the new phones of its users only while it sees them in a room together
    with somebody there. The rooms of a dissolved community do not go from both at the same
    moment, so hs2 can miss a phone and still take its list for current. In an encrypted
    community nobody there would write for that phone."""
    owner, first, _ = community(hs1, stamp)
    rita = hs2.login(f"rita{stamp}")
    people = {}
    for name in ("tom", "uma"):
        phones = [hs1.login(f"{name}{stamp}") for _ in range(2)]
        people[name] = (phones[0], [new_device(phone) for phone in phones])
        assert phones[0].join(first)[0] == 200
    assert rita.join(first, hs1.name)[0] == 200

    def here(space_id: str) -> set[str]:
        return set(
            rita.ok("GET", f"/_matrix/client/v3/rooms/{q(space_id)}/joined_members")["joined"]
        )

    met = {user.user_id for user, _ in people.values()}
    wait_for("hs2 to know who is in the first community", lambda: met <= here(first))
    for user, (old, new) in people.values():
        # What hs2 is told now it has only in its database, until it is asked again.
        assert devices(rita, user) == {old, new}
        known = f"user_id = '{user.user_id}' AND device_id = '{new}'"
        sql(hs2, f"DELETE FROM device_lists_remote_cache WHERE {known}")
        assert devices(rita, user) == {old}

    def comes(name: str, host: User, space_id: str) -> None:
        user, phones = people[name]
        assert host.act(space_id, "invite", user.user_id)[0] == 200
        wait_for(f"{name}'s invitation", lambda: space_id in invitations(user))
        assert devices(rita, user) == {phones[0]}
        assert user.join(space_id, host.server.name)[0] == 200
        wait_for(f"hs2 to know that {name} came", lambda: user.user_id in here(space_id))
        wait_for(
            f"rita to see every phone of {name}", lambda: devices(rita, user) == set(phones), 10
        )

    comes("tom", rita, rita.create_community(join_mode="invite"))
    # And into one of another server that somebody of hs2 is in.
    theirs = owner.create_community(join_mode="invite")
    assert owner.act(theirs, "invite", rita.user_id)[0] == 200
    wait_for("rita's invitation", lambda: theirs in invitations(rita))
    assert rita.join(theirs, hs1.name)[0] == 200
    comes("uma", owner, theirs)


def test_a_server_restored_from_a_backup_asks_for_the_devices_of_others_anew(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    """Whoever got a new phone since the backup was reported to hs2 before it went back, and
    hs1 does not say it again."""
    owner, space_id, _ = community(hs1, stamp)
    old = new_device(owner)
    rita = hs2.login(f"rita{stamp}")
    assert rita.join(space_id, hs1.name)[0] == 200
    current = (
        f"SELECT count(*) FROM device_lists_remote_extremeties WHERE user_id = '{owner.user_id}'"
        " AND user_id NOT IN (SELECT user_id FROM device_lists_remote_resync)"
    )
    wait_for(
        "hs2 to keep a list of the owner's phones",
        lambda: devices(rita, owner) == {old} and sql(hs2, current) == "1",
    )
    back_up(hs2)
    new = new_device(hs1.login(f"owner{stamp}"))
    wait_for("hs2 to be told of the new one", lambda: devices(rita, owner) == {old, new})
    bring_back(hs2)
    wait_for("rita to see the new one again", lambda: devices(rita, owner) == {old, new}, 10)


def test_an_admin_of_the_other_server_takes_an_application_from_there(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner, space_id, channels = community(hs1, stamp)
    sam = hs2.login(f"sam{stamp}")
    join_everything(sam, space_id, channels, hs1.name)
    appoint(owner, space_id, sam)
    wait_for("sam's admin level on hs2", lambda: level(sam, space_id, sam.user_id) == 50)
    settings = owner.content(space_id, SETTINGS)
    status, body = owner.put_state(space_id, SETTINGS, "", {**settings, "join_mode": "approval"})
    assert status == 200, body
    wait_for(
        "the knock join rule on hs2",
        lambda: (sam.content(space_id, "m.room.join_rules") or {}).get("join_rule") == "knock",
        SETTLE_S,
    )

    rita = hs2.login(f"rita{stamp}")
    status, body = rita.join(space_id, hs1.name)
    assert status == 403, body  # applications only
    answer = f"朋友介绍的 {stamp}"

    def application() -> str | None:
        event = sam.state(space_id).get((MEMBER, rita.user_id))
        if event is None or event["content"].get("membership") != "knock":
            return None
        return str(event["content"].get("reason"))

    def on_hs1(membership: str) -> bool:
        return owner.membership(space_id, rita.user_id) == membership

    status, body = rita.knock(space_id, hs1.name, answer)
    assert status == 200, body
    assert wait_for("the application on hs2", application, SETTLE_S) == answer
    wait_for("the application on hs1", lambda: on_hs1("knock"), SETTLE_S)
    # Turned down on hs1; rita applies again and sam, on hs2, lets her in.
    assert owner.act(space_id, "kick", rita.user_id)[0] == 200
    wait_for("the refusal on hs2", lambda: application() is None, SETTLE_S)
    status, body = rita.knock(space_id, hs1.name, answer)
    assert status == 200, body
    assert wait_for("the second application on hs2", application, SETTLE_S) == answer
    assert sam.act(space_id, "invite", rita.user_id)[0] == 200
    assert wait_for("rita in the space", lambda: rita.join(space_id)[0] == 200, SETTLE_S)
    wait_for("rita's join on hs1", lambda: on_hs1("join"), SETTLE_S)

    def waiting() -> set[str] | None:
        status = owner.status(space_id) or {}
        for entry in status.get("pending_invites", []):
            if entry["user_id"] == rita.user_id:
                return set(entry["channels"])
        return None

    # Encrypted: no channel invitations from the reconciler, a place on the waiting
    # list instead. Sam's app invites her to files; she joins general on her own.
    assert wait_for("rita on the waiting list", waiting, SETTLE_S) == set(channels)
    assert sam.act(channels["files"], "invite", rita.user_id)[0] == 200
    wait_for("the files invitation", lambda: rita.join(channels["files"])[0] == 200, SETTLE_S)
    assert rita.join(channels["general"], hs1.name)[0] == 200
    wait_for("two channels off the list", lambda: waiting() == {"announcements"}, SETTLE_S)
    assert rita.send_text(channels["general"], "大家好，我是新来的")[0] == 200

    # Invite-only: no more applications, but an invitation from hs1 still brings
    # someone of hs2 in.
    settings = owner.content(space_id, SETTINGS)
    status, body = owner.put_state(space_id, SETTINGS, "", {**settings, "join_mode": "invite"})
    assert status == 200, body
    wait_for(
        "the invite join rule on hs2",
        lambda: (sam.content(space_id, "m.room.join_rules") or {}).get("join_rule") == "invite",
        SETTLE_S,
    )
    tom = hs2.login(f"tom{stamp}")
    status, body = tom.knock(space_id, hs1.name, answer)
    assert status == 403, body
    assert owner.act(space_id, "invite", tom.user_id)[0] == 200
    assert wait_for("tom in the space", lambda: tom.join(space_id)[0] == 200, SETTLE_S)


def to_device(user: User, since: str | None) -> tuple[list[dict[str, Any]], dict[str, Any], str]:
    """One incremental sync: the to-device messages, the rooms and the next token."""
    body = user.sync(since)
    return body.get("to_device", {}).get("events", []), body.get("rooms", {}), body["next_batch"]


def test_an_applicant_whose_server_has_nobody_in_the_space_hears_the_refusal(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner, space_id, _ = community(hs1, stamp, join_mode="approval")
    rita = hs2.login(f"rita{stamp}")
    *_, since = to_device(rita, None)
    status, body = rita.knock(space_id, hs1.name, f"朋友介绍的 {stamp}")
    assert status == 200, body
    wait_for("the application on hs1", lambda: owner.membership(space_id, rita.user_id) == "knock")
    kick = {"user_id": rita.user_id, "reason": f"名额已满 {stamp}"}
    status, body = owner.call("POST", f"/_matrix/client/v3/rooms/{q(space_id)}/kick", kick)
    assert status == 200, body
    removal = owner.state(space_id)[(MEMBER, rita.user_id)]
    received: list[dict[str, Any]] = []
    knocking: set[str] = set()
    left: set[str] = set()

    def told() -> dict[str, Any] | None:
        nonlocal since
        events, rooms, since = to_device(rita, since)
        received.extend(events)
        knocking.update(rooms.get("knock", {}))
        left.update(rooms.get("leave", {}))
        for event in received:
            if event["type"] == "org.usir.community.application_closed":
                return event
        return None

    message = wait_for("the refusal on hs2", told, SETTLE_S)
    assert message["sender"] == f"@usir-service:{hs1.name}"
    assert message["content"] == {
        "v": 1,
        "community": {"server_name": hs1.name, "space_id": space_id},
        "outcome": "refused",
        "event_id": removal["event_id"],
        "ts": removal["origin_server_ts"],
        "reason": f"名额已满 {stamp}",
    }
    # Synapse sent hs2 the knock's answer but not the leave: nobody of hs2 is in the
    # space, which is why the message is needed.
    assert space_id in knocking and space_id not in left
    # Applying again still works, and the owner sees the new application.
    status, body = rita.knock(space_id, hs1.name, f"再申请 {stamp}")
    assert status == 200, body
    wait_for("the new application", lambda: owner.membership(space_id, rita.user_id) == "knock")


def test_an_applicant_whose_server_has_nobody_in_the_space_takes_the_application_back(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner, space_id, _ = community(hs1, stamp, join_mode="approval")
    rita = hs2.login(f"rita{stamp}")

    def on_hs1(membership: str) -> bool:
        return owner.membership(space_id, rita.user_id) == membership

    assert rita.knock(space_id, hs1.name, f"朋友介绍的 {stamp}")[0] == 200
    wait_for("the application on hs1", lambda: on_hs1("knock"), SETTLE_S)
    # Synapse alone would keep it to hs2; the module tells hs1 before it answers.
    assert rita.leave(space_id)[0] == 200
    assert on_hs1("leave")
    assert rita.knock(space_id, hs1.name, f"还是想加入 {stamp}")[0] == 200
    wait_for("the second application on hs1", lambda: on_hs1("knock"), SETTLE_S)


@pytest.mark.usefixtures("hs2_without_checks")
def test_invalid_writes_of_a_server_without_checks_are_ignored_and_undone(
    hs1: Homeserver, hs2: Homeserver, stamp: str
) -> None:
    owner, space_id, channels = community(hs1, stamp)
    adam = hs1.login(f"adam{stamp}")
    assert adam.join(space_id)[0] == 200
    rita = hs2.login(f"rita{stamp}")
    join_everything(rita, space_id, channels, hs1.name)
    appoint(owner, space_id, adam, rita)
    wait_for("rita's admin level on hs2", lambda: level(rita, space_id, rita.user_id) == 50)
    until = now_ms() + 3_600_000

    cases = [
        (owner.state_key, {"v": 1, "until_ts": until}, "invalid_mute_target"),
        (adam.state_key, {"v": 1, "until_ts": until}, "invalid_mute_target"),
        (f"nobody{stamp}:{hs1.name}", {"v": 1, "until_ts": "soon"}, "invalid_format"),
    ]
    for state_key, content, reason in cases:
        status, body = rita.put_state(space_id, MUTE, state_key, content)
        assert status == 200, body  # hs2 let it through
        event_id = body["event_id"]
        entry = wait_for(
            f"{reason} recorded", lambda event_id=event_id: rejected(owner, space_id, event_id)
        )
        assert entry["reason"] == reason
        assert entry["state_key"] == state_key
        # The service account wrote the mute back to no mute.
        wait_for(
            "the mute undone",
            lambda state_key=state_key: owner.content(space_id, MUTE, state_key) == {},
        )
    # Nobody lost their voice.
    for room_id in channels.values():
        assert level(owner, room_id, owner.user_id) == 90
        assert level(owner, room_id, adam.user_id) == 50
    wait_for("the owner in general", lambda: channels["general"] in owner.joined_rooms())
    assert owner.send_text(channels["general"], "我还能说话")[0] == 200
    # Owner-only settings stay out of an admin's reach by the Matrix rules alone.
    status, body = rita.put_state(space_id, ROLES, "", {"v": 1, "admins": []})
    assert status == 403, body
